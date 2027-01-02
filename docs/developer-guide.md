# PoBR Developer Guide

[Player guide](user-guide.md) · [CLI](cli.md) · [Web](../web/README.md) · [Data](cross-repo-guide.md) · [Release](../RELEASING.md)

For a first change, [build the CLI](#toolchain-and-pack-inputs), [run a session](#try-a-session) and [locate the owning module](#where-changes-belong). See [native inputs](#native-inputs-and-units) for field conventions and [verification](#verify-and-document-changes) for the full gate.

## Toolchain and pack inputs

Run commands from the repository root. For a prebuilt CLI, go straight to the [download and verification instructions](../README.md#download-the-cli). Install Git, rustup, mise, a native compiler, Bash and jq. Review [mise.toml](../mise.toml) and [rust-toolchain.toml](../rust-toolchain.toml) before trusting the checkout. The Web build uses pnpm with a frozen lockfile. Bun runs the SDK, Worker and Web tests.

```sh
mise trust
mise install
mise exec -- rustup toolchain install --no-self-update
mise exec -- cargo build --locked -p pobr
./target/debug/pobr --version
./target/debug/pobr --skill session | ./target/debug/pobr serve --stdio
```

You can [try a session](#try-a-session) without game data. For native game IDs, install the [locked runtime](cross-repo-guide.md). The first run downloads public dependencies and one prebuilt archive. No account, API key or client directory is required.

```sh
mise run data:prepare
./target/debug/pobr doctor --pack web/public/data/game-pack.json
```

## Try a session

Run this [session fixture](session.ndjson) from the repository root. It opens a build with 300 base mana, raises the pool by adding a source packet in a what-if evaluation, and reads the baseline again.

```sh
mise exec -- cargo run --quiet --locked -p pobr -- serve --stdio < docs/session.ndjson
```

Expect the what-if delta to be 20 mana, the baseline to remain 300, and the final reply to confirm that the session closed. A client should read `result.session_id` from the open reply. The fixture starts a fresh process, so its first session is `1`. See [`StdioReq`](../apps/cli/src/serve.rs#L19) for request shapes and [`packages/sdk/src/index.ts`](../packages/sdk/src/index.ts) for the WASM client contract.

### Sessions and diagnostics

CLI and WASM share [SessionStore](../crates/core/src/session_store.rs). Loading a game pack clears locale data for future imports. Existing sessions retain their pack until closed. Loading the same language again replaces its templates. When constructing a pack directly in Rust, call `sort_for_lookup()` after editing indexed tables. The pack compiler and JSON loader do this automatically.

Pass a partial `BuildSpec` to `calc` or `open_session`. Unknown top-level fields are rejected. For build documents, use the matching import operation. For native support ranking, supply candidates such as `[{"gem":"SupportAddedChaosDamagePlayer"}]`. Use `buffs` for persistent effects or pass explicit support packets. A ranking requires complete baseline and candidate evaluations. Unknown or inapplicable links remain visible in the diagnostics.

PoB2 tree groups retain `skill_nodes` on import. The engine resolves the selected passive variant, drops a refunded buff from the evaluation and rejects a mismatched active grant.

For socketed jewels, keep the native base ID in `provenance.entity_id` and the unique name in `provenance.unique_name`. A jewel with no ordinary modifiers can carry its identity in a packet with empty `slots`. For older web clipboard packets with a display title in place of the ID, a matching item header can supply the base.

Imported colour pairs describe the socket inventory. With a game pack, each evaluation recomputes Ruby, Emerald and Sapphire pairs from eligible jewels after applying shared limits and socket grants. Editors that modify the inventory directly must clear the imported pair conditions. Otherwise, removing the last jewel leaves those values as explicit inputs to a build with no jewels.

The optional `rune_slots` array stores PoB2 `[slotName, runeName]` pairs from the active item set. The engine resolves these separately from item sockets when the tree grants `enable_chakras`. Unverified grants, including duplicate sockets and item-local modifiers without an owning item, remain in the coverage report.

Cadigan's Forge applies Ward cost efficiency only to the chosen skill. For a persistent choice, `buff_stats` reports the waived `base_spirit_reservation` and the flat `support_spirit_reservation` separately. Linked supports still contribute to reservation when Atziri's Communion converts it to life.

The [HTTP Worker](../apps/worker/src/index.ts) supports session-free catalog searches at `POST /api/catalog` with `kind`, an optional `query` object and `locale`. For example, `{"kind":"monsters","query":{"query":"Plague Harvester","limit":5}}` searches names and native identifiers. Native identities can include monsters without a modeled action or confirmed capture eligibility.

The Worker also accepts `/api/decode-item` with `text`, `locale` and `slot`, and `/api/eval-batch` with `build`, a list of patch lists in `patches`, and `metrics`. Read the flat `values` array in row order using `metric_ids`. Each row has its own `complete`, `unsupported_counts`, `excluded_counts`, `inactive_counts` and `added_unsupported_counts` entry. Added counts compare occurrences by source, stat, reason and value across unsupported, excluded and ambiguous entries. Tree rows use the same comparison against the original build.

### Plan passive paths and refunds

Open a session with a game pack. Send `plan_tree` over stdio, call `session.planTree(request)` in the SDK, or POST `{ "kind": "tree", "build": ..., "request": ... }` to `/api/plan`. Use the matching UI catalog for start IDs. Keep allocated and planned IDs on the original graph. The engine selects class effects from `build.class_name` and uses the original position for size, connectivity and jewel radius. Include all three weapon sets and any filled sockets known only to the editor in `scope.weapon_sets` and `scope.protected_ids`.

```jsonl
{"op":"plan_tree","session_id":1,"request":{"scope":{"class_starts":[44683,47175,50459,50986,54447,61525],"start_node":47175},"mode":"route","metric":"max_life","budget":5,"reallocate":false}}
```

[TreeAction](../crates/planner/src/tree/mod.rs) also supports `paths` for hover paths and bridge checks, `power` for gain per point, and `refund` for connected cuts. Power and refund scans prioritize coverage before gain. They omit candidates when the selected projectile path is impossible in the baseline or the candidate. Routes with `reallocate` spend exactly the refunded budget or return an empty plan.

### Exchange an active stage

Load a game pack and its English locale pack for ascendancy names. The following requests use the same [document](../crates/core/src/build_document.rs) in the CLI and WASM. The CLI accepts one request per line.

```jsonl
{"op":"load_locale_pack","path":"locale-en.json"}
{"op":"export_build_code","build":{"class_name":"Witch","level":18},"meta":{"ascendancyName":"Infernalist","notes":"Act 2"}}
{"op":"export_planner_file","build":{"class_name":"Witch","level":18},"meta":{"name":"Act 2"}}
{"op":"import_planner_file","json":"{\"name\":\"Act 2\",\"passives\":[],\"skills\":[],\"inventory_slots\":[]}"}
```

The [SDK](../packages/sdk/src/index.ts) and WASM share three import methods. Pass a PoB2 code to `importBuildCode`, raw Planner text to `importPlannerFile`, or a WeGame JSON string to `importWeGameJson` after loading the China locale. Use `import_build_code`, `import_planner_file` or `import_wegame` over stdio. Keep the returned `meta` with `build` and `summary`. Read gem levels, IDs and the main group from `meta.skillGroups` and `meta.mainSocketGroup`. The latter is one-based, with zero for no selection.

For PoB2, use `meta` alongside `build` for export. The selected skill determines `activeWeaponSet` when the saved set cannot use it. Use `slotItemIds` to look up original item text in `vaultItems`, including inactive weapon sets. Core applies campaign rewards once. The Web editor supplies missing Boss encounter defaults unless `hasNativeInputs` is true.

The [one-shot CLI](cli.md#import-and-calculate) uses the same importer. `import-code` writes only `build` to stdout for `calc -b -`. Repeat `--locale-pack` to add matching Chinese modifier templates. PoB2 and WeGame imports consider all loaded templates for each modifier before resolving ambiguity. Clipboard decoding uses the requested language. If the import has unresolved inputs, stderr receives one JSON object with `unmatched_item_lines` and `import_unsupported_count`. The build retains `import_unsupported` even with `--fields`.

WASM accepts the serialized document without `op` in `exportBuildCode` and `exportPlannerFile`. The former returns the code directly. Parse the latter as JSON to read `json` and `warnings`. The [format tests](../crates/core/tests/m1_domains.rs) cover supported hints and rejection cases.

## Where changes belong

- [PoBR Data](https://github.com/ackness/pobr-data) supplies verified runtime files and the Rust types re-exported by `pobr-core`. Keep rules and evaluations in the application. Use PoB2 only for comparison.
- `crates/planner` composes core queries. CLI, WASM, SDK, and Worker adapters expose those operations to callers. When adding a binding, verify a numerical effect through the public evaluation API and retain a regression case for unsupported behavior.
- [Web](../web/README.md) imports the shared SDK and uses a local WASM worker by default. It can connect to the optional [HTTP Worker](../apps/worker/src/index.ts). A host must initialize its WASM bindings and load the game pack before calling `createWorkerHandler(bindings)`. The default entry expects a host-provided `POBR_WASM` binding and reports HTTP 503 for calculations when absent. The Pages Worker serves the public import and trade routes separately.
- The WASM export `coreVersion()` returns the Cargo workspace version without a leading `v`. The browser worker and HTTP `GET /health` expose it as `core_version` when available. The site's `/version.json` identifies the bundled WASM, which can differ from a remote engine.

Run `mise exec -- bun scripts/sync-metric-ids.ts` after changing `MetricId`, then assign each new metric to a Web display group. The SDK test checks the exact set against core. Charge generation uses charges per minute. Dodge distance uses tenths of a metre. Hit chances are fractions and damage taken multipliers use 100 for the unmodified value. Flask and charm recovery, rate, charge cost and duration multipliers use 100 for the unmodified value. Native action and geometry parameters appear in `active_skill_stats`, with a `minion:` prefix for the companion's skill.

## Native inputs and units

### Pack contract

The [upstream compiler](https://github.com/ackness/pobr-data/tree/main/crates/pack) produces game pack **18**, locale packs **2** and UI catalog **1** together. It joins `BuffTemplates.Buff_StatValues` to `BuffDefinitions.GrantedStats` in order. The optional input stat list has a different role and may be empty. It uses `MonsterTypes.BaseDamageIgnoresAttackSpeed` to distinguish per-hit and per-second damage.

Combat constants are decoded from verified `GameConstants` rows, including their divisors. Standalone evaluations use defaults checked against the pinned client.

Both tree consumers use the same projected jewel radii from `PassiveJewelRadii` and `PassiveTreeJewelDistanceMultiplier`. The compiler checks the client socket level cap against each support or granted effect and its last level row. Only marked effects copy levels. Strike sequences use native stat-set links and `UseSetAttackMulti` to distinguish an authored 100% hit from inherited scaling.

The `gem_effects` map resolves item and active skill IDs. `passive_skills` links each passive definition to its native grant and any generic effect sharing its active skill. Prism of Belief uses `SkillGemsForUniqueStat.Index` from the client, paired with the level roll in the same packet.

Each stat description carries ordered `units` pairs. Multiply a displayed number by its scale and add its offset to recover the native value. Omitted units mean identity. Old packs used one sign and rate for a line, so reimport affected item text and build codes after upgrading.

Item decoding returns one result per modifier. Wrapped descriptions have `source_lines` on each candidate. A single physical line omits this field. Blank lines and separators end a group. A resolved description can still contain unsupported effects, including historic jewel seeds whose passive replacements are unknown.

### Passive grants and supports

The pack compiles Affinity selections by native tier and key. Each line can supply comma-separated modifier tags in `provenance.mod_tags`. Otherwise the engine uses the intersection and union of client modifier tags for the supplied `provenance.unique` rarity and flags any difference that changes an unlocked tier.

For socketed curses (Blasphemy / Ezomyte Standard) and banners sustained by Enduring Legacy (`EnduringLegacyReservationPlayer`), `meta_links` maps the child effect ID to a pair of the meta gem effect ID and level. The engine validates the granted support against the child and reads its level row from the pack.

For colour thresholds, `socketed_supports` lists each enabled support in the active set once per socket. The pack provides each support’s `SkillGems.GemColour`. Without a full layout the engine counts the main links. Explicit scenario counts override the corresponding totals.

For Virtuous Barrier, `socketed_skills` lists the enabled active gems on this weapon set. Exclude supports and skills granted by items or passives. Each single-attribute gem adds two to its Mote limit. Other gems add one to each required attribute. Set `strength_motes`, `dexterity_motes` and `intelligence_motes` in `scenario.vars` for the observed counts.

### Character and equipment

Imported characters carry `base_pool_level`, the level at which `base_life` and `base_mana` were measured. Editing `level` applies +12 life and +4 mana per level before attributes and modifiers. Omit the field for fixed pools. New and imported characters start with 7 base Evasion at every level. An explicit `base_evasion` already includes this amount.

For native equipment, attach `provenance.augments.names` to one packet per item using the canonical socketable names. The engine counts each socket by `SoulCoreTypes.Id` and applies Bonded grants before gem levels. Explicit counts override automatic counts. Reimport older builds to recover socket sources.

An `item_armour_overrides` entry contains a slot, base ID, `[armour, evasion, energy_shield, block]` and optional ward and quality. Positive displayed values take precedence. An absent value or zero uses the base with local rolls. Set the packet's `provenance.entity_id` to the base ID to distinguish armour slots. Shield attacks use these local defences before global increases. A single combined stat adds armour and evasion before taking whole steps. Separate stats take their steps independently.

The game pack includes per-base data from `Flasks` and `ComponentCharges`. A missing row on an equipped flask or charm produces `missing_flask_properties`. For native builds, key `flask_quality` and `flask_unique` by base ID and use the same ID in each item's `provenance.entity_id`. Set `flask_unique` to true for unique flasks, false for other rarities and omit the entry for unknown rarity. The native export preserves this distinction even without clipboard text. Local rolls require one matching base and slot. The optional `scenario.charm_event` accepts a single event such as `"freeze"`. See [the SDK](../packages/sdk/src/index.ts) for the list.

On a Sceptre, supply the displayed Spirit as one `base_spirit` stat, even when it is zero. Set the packet's `provenance.entity_id` to the equipped base ID. This value includes local rolls. Keep global Spirit modifiers on their own sources.

Each flask or charm's optional `kill_charges` maps the killing skill ID to the immediate and additional four-second grants from one kill, starting empty.

### Observed events and minions

For custom Rust rules, use `FlagId::CannotBuild` with the affected ailment or control tag. This replaces the separate Ignite, Shock, Bleed, Poison and Freeze flags. A restriction on the source damage uses `FlagId::CannotContribute` with both the damage type and the ailment. Equipment restrictions apply across the player's skills. A link applies only to its own skill.

`WeaponSpec.base_poison_dps` and `BuildSpec.base_ignite_dps` supply base rates before ailment magnitude, speed and enemy mitigation. Each hand competes for the Poison cap after these modifiers.

`ModKey::ResourceLoss` replaces `WardDrain`, `ManaDegenPct` and `RageLifeDegenPct`. Tag the resource and normalize the rate to units per second. Use `ModTag::PercentStat` for a percentage of the pool and `ModTag::PerVar` for stacks. Recovery modifiers scale regeneration before losses. A share of the player's base life regeneration references `StatRef::BaseLifeRegen`.

On equipment with decoded rolls, set `Provenance.counts_corrupted_item` once on its first packet. The engine counts active items before applying equipment effects. Use `ScenarioVar::CorruptedItems` only for additional pieces without packets. Old builds with a single total continue to work.

For defence gains, use `BaseLife`, `BaseMana` or `BaseEvasion` on `StatRef`. Energy Shield gained from another pool uses `ModKey::GainedEnergyShield` so it cannot convert again. Ward from body armour uses `ModKey::Ward` with `PerStat` on `BodyArmourAndEvasion` or `BodyEs`, replacing `WardFromBodyDef`.

Use `AggMode::Total` for amounts added to a defence's total after increases and multipliers. Full conversions carry this amount separately to the destination's total. Keep it out of both base pools.

For a share of equipped weapon damage, use `ModTag::PercentStat` with `StatRef::MainHandDamage(damage_type)` in place of `EffectOp::CrossActorSnapshot`. Bind each eligible type to base attack damage on the recipient. The grant preview and the selected minion read the same entries. The preview reports the mean. The minion keeps each bound through conversion and maximum damage modifiers. A known grant range does not supply missing endpoints for an average-only monster attack.

Bind flat and percentage-derived Deflection to `ModKey::DeflectionRating` with `PercentStat` for armour or evasion contributions. This replaces `DeflectionFromArmour` and `DeflectionFromEvasion`. `DeflectChanceLuck` replaces `FlagId::LuckyDeflect` and accepts either sign. Elemental armour steps use `ArmourAppliesToElem` with `PerStat` on `DeflectChance` or `LowElementalResists`, replacing `ArmourToElemPerLowRes`.

`use_max_charges` selects the player limits in Power, Frenzy, Endurance order. A selected limit takes precedence over any placeholder in older builds. New imports omit the numeric count for this mode. Export drops stale counts for automatic charge types before comparing the native extension. Read the corresponding `max_*_charges` metric to display the value. For relevant charge variables, `scenario_sources` reports `derived` for the limit and `explicit` for a fixed value, including zero. `SetScenarioVar` clears the corresponding maximum selection.

To evaluate one projectile impact, set `scenario.projectile` to `{}` for the first hit or supply the previous events, for example `{"pierced":1,"forked":true,"chained":0,"terrain_chain":false}`. A missing path remains unresolved where the result depends on it. Use [the SDK](../packages/sdk/src/index.ts) for the accepted values.

For Elemental Conflux, `scenario.vars.conflux_element` follows PoB2’s `elementalConfluxElement` choices. Set 1 for the mean multiplier under equal odds, 2 for lightning, 3 for cold or 4 for fire. The mean is applied before mitigation and ailment thresholds. For a mean of final metrics, run three independent `evalBatch` rows with choices 2, 3 and 4 and require availability in every row. The unknown choice stays unresolved. The full selected-element bonus is in `buff_stats.ElementalConfluxPlayer.conflux_more_pct`.

`seconds_since_freezing_mark_activated` and `seconds_since_voltaic_mark_activated` can establish `seconds_since_mark_activation` for generic rewards. A cast (`conditionCastMarkRecently` in XML) and the target's current Mark are separate inputs. Read `mark_buff_seconds` and `mark_buff_remaining_seconds` from the skill's buff stats. The remaining time is reported only for a supplied clock.

For a single batch, pair `purple_flames` with `seconds_since_purple_flame_pickup`. Without a dedicated clock, the original `seconds_since_remnant_pickup` remains a fallback. Only a source that grants the player a personal bonus exposes `purple_flame_delay_seconds`. A specific pickup can satisfy recent pickup conditions without triggering unrelated delayed rewards. Keep these timers in the native build when sharing a scenario. Standard XML carries the stack count and Conflux choice but lacks the event ages.

Set either `scenario.vars.current_mana` (whole points, including observed overflow up to 1.5 times maximum) or `missing_mana_pct` (0–100). A `set_scenario_var` patch for either replaces the other. Raw builds with both observations or an invalid amount report `invalid_event_input`. The amount is resolved after maximum mana and before costs. The report exposes `skill_use.current_mana` and, for eligible skills with a known Pact gain, `skill_use.pact_fire_gain_pct`. A missing amount on a qualifying hit keeps the existing `missing_scenario_input:missing_mana_pct` diagnostic. Either input resolves it. Use the percentage for interchange with PoB2. Only PoBR preserves an absolute observation in its native extension.

Use `scenario.vars.seconds_since_sands_of_time` to select a point in the 20-second cycle. Omitting the clock leaves both modifiers unresolved. For Twister and Earthshatter, `whirlwind_stages` and `earthen_pillars` count the stages consumed and pillars present. They default to zero and cap at three and the current skill limit respectively.

Enemy Fire, Cold and Lightning Penetration apply only to incoming hits. Build Code imports read the explicit encounter values first, then the matching enemy placeholders. Penetration cannot lower a resistance below zero or change the resistance displayed on the character panel.

For bonuses that require your own full Armour Break, select both `enemy_armour_broken` and `enemy_armour_broken_by_you`. The source alone cannot turn a partial break into a full one. A pinned enemy that cannot act may still deal damage through existing effects.

For Brittle Armour, enable the enemy state and its source together. `enemy_frozen_by_brittle_armour` qualifies `enemy_frozen` for armour break from physical hits. `enemy_armour_broken_by_brittle_armour` qualifies a fully broken target for extra cold damage taken from hits. A generic freeze or break alone grants neither bonus.

When duplicate buff sources include a group with several active gems, Web sends the indexed candidates in `duplicate_buff_groups`. Core filters supports claimed only by sibling skills before comparing the sources. Evaluation and export consume this hint alongside `buff_group_actives`. A conflicting group remains visible in `import_unsupported`.

Only a resolved calculation can place a known modifier in `coverage_gate.inactive`. Recompute eligibility for each patch. Inactive entries retain the source, stat and value but count toward neither modeled slots nor blocking issues. Missing data, invalid links and unresolved effects still block completeness.

Shared missing inputs use `missing_scenario_input:<field>` in `coverage_gate.unsupported`. Only offer an input for this reason. Intentional exclusions listed in `EXCLUDED_REASONS` — unknown live rolls (`in_game_random_effect`), deferred event sequences (`complex_mechanic`), and alternate-tree jewel rewrites (`unmodeled_alternate_tree`) — are routed into `coverage_gate.excluded` while keeping `complete: false`. Existing saves may contain `scenario.stolen_mods` or `scenario.projectile.arrow`. These values can round-trip but have no numerical effect.

The SDK helper `scenarioRequirements(report)` groups missing-input diagnostics by field and attaches only the metric IDs that cite the same reason in `unavailable_metrics`. The Web trial uses the normal scenario editors with a disposable build, then re-evaluates it through the active adapter. Side-by-side changes describe the entire entered scenario. No additional dependencies are inferred from stat IDs.

Check `unavailable_metrics` in single evaluations and `unavailable_indices` in batch results before displaying, scoring or comparing numeric cells. An observed `trigger_rate` of zero means idle. When the activation rate is missing, show the per-hit estimate and request the observed rate. Eligible automatic triggers can also use `trigger_events_per_second` and `trigger_energy_per_event`. See [damage results and scenario sources](build-benchmark.md#reading-a-damage-result).

For a custom minion, supply `skill_types` to distinguish a companion from other minions. A standalone untyped actor previews both kinds of modifiers. A native summon uses its owning skill's types. Regeneration based on your maximum life reads the owner’s pool.

Keep enabled packs in `active_buffs`. A `CreatesPackCompanion` skill requires a unique native variety from `MinionType`. Its group results live in `buff_stats`. For Packleader, `melee_attacks_used_recently` and `prior_melee_attacks` count uses aged [0, 4) and [4, 8) seconds. Both default to zero. Set `pack_commanded` for an explicit attack order.

### Reading a report

Use Rust `eval_with_sources`, the SDK's single-session `eval`, or CLI `eval` with `"sources":true` for `hit_breakdown`. Each player hand reports `before_mitigation` and `after_mitigation` in Physical, Fire, Cold, Lightning, Chaos order. Both use the selected critical averaging policy. Sum the latter and multiply by `hit_chance` (0–1) to recover `average_hit`. The `sequence_damage` field includes repeats with each hit mitigated separately. No action rate has been applied yet. A missing trigger rate can leave this breakdown available. Non-hitting skills and batch queries omit it.

Use `pobr calc --pack web/public/data/game-pack.json -b @build.json --fields spirit_budget,complete,coverage_gate --json` with a projected build to inspect Spirit. The optional `reservation_groups` input holds the projected inventory in the same format as `BuildMeta.skillGroups`. It includes active groups and socketed owners that reserve across sets. Cross-set payment alone grants no buffs or linked effects. The optional `reservation_sets` records the original `saved` and currently projected `effective` set, both numbered 1–3. Changing weapons requires reprojecting equipment, passives and skills together. XML import and the Skills editor project this list. Pass an empty array only for a known empty selection. An omitted projection leaves `spirit_budget` absent. When present, the projection also supplies life conversions and supersedes the legacy `life_reserved_groups` list. XML export marks display-only skill sets with `pobrReservationGroups="unknown"` to preserve legacy planner behavior. Each `MultipleReservation` owner needs its own integer `count`. The cost of a support belongs to its socket group. The reserving gem supplies the resource tags and linked curses or banners contribute through the meta owner.

XML preserves the original choice with `pobrSavedWeaponSet` when needed. A set without a selected action uses `pobrNoMain` to prevent fallback to a different weapon set. Positional group IDs are assigned after redundant passive grants coalesce.

Each transformed minion gem carries its own `skillMinion` variety ID. Use `pobr catalog monsters --pack web/public/data/game-pack.json --q "Plague Harvester" --json` or `client.searchCatalog("monsters", { query: "Plague Harvester" })` for native IDs. The pack maps the transformed effect back to its capture skill through `base_skill_effects`. A `skills` catalog search by exact effect ID returns this relation in `detail.base_skill_effect`, including for inactive sockets without a reservation row. For a beast with native experience multiplier E, the estimated share in basis points is 30 × floor(√(100 × E)). The Spectre estimate is floor(template × (E / 100)^(3/4)) per instance. The two curves agree with the published [Cinder Spider](https://poe2db.tw/us/Cinder_Spider), [Rabid Dog](https://poe2db.tw/us/Rabid_Dog), [Werewolf Prowler](https://poe2db.tw/us/Werewolf_Prowler) and [Bramble Hulk](https://poe2db.tw/us/Bramble_Hulk) values. Treat these as estimates pending in-game measurements. Each budget row reports fixed points in `spirit` and an optional effective `percent` of total Spirit. Add the percentage shares in basis points and round the combined pool charge up once. A missing pool leaves the resulting percentage cost unknown.

Detailed evaluations include `spirit_budget.breakdown` for priced owners, including waived and Life-converted rows. Each row gives the resource, effective gem inputs, payment count, contributing links, multipliers, fixed cost before and after rounding, and any percentage share. The `claims` on a support are eligible effects. A child-only claim still contributes one group cost. The `issues` list names unresolved owners and links, with machine-readable reasons. `known_fixed` plus the resolved pooled charge `percent_cost` gives the lower bound `known_reserved`. If a percentage charge needs an unknown pool, only the fixed portion contributes to the bound. A positive `minimum_shortfall` can coexist with an unknown exact balance.

The budget reports `within_budget`, `over_budget` or `unknown`. Each known cost has a group ID. `unknown_groups` identifies unresolved groups. An unknown cost leaves `reserved` and `remaining` null. A missing equipment pool leaves `total` and `remaining` null. This check is independent of metric coverage. Candidate reports expose `baseline_spirit_status` and per-row `spirit_status`. With a projection, the planner ranks candidates that meet the Spirit budget and pass both coverage checks. A candidate may repair a baseline shortfall. Legacy metric-only sessions retain their coverage semantics.

A selected socketed action can report `skill_executor` as `trigger`, `clone` or `companion`. The native support granted by the host defines allowed and excluded child types. Other granted effects remain separate targets for linked supports. Preserve the ordered `linked_group_actives` on group edits so a hosted action stays distinct from a standalone copy. Host-added types follow the socketed action through its grants, including ammunition shots and support-granted effects. Background buffs use the same eligibility rules. The editor forwards potential trigger groups with this context. Core verifies the hidden grant before scheduling a trigger. Actions without a supported energy calculation require an observed or scheduled rate for sustained damage. The optional `reservation_owner` identifies the other skill whose types select global Spirit efficiency modifiers for the chosen action. Group-specific quality is included in the cost breakdown. For clone and companion actions, `unavailable_metrics` marks unsupported player hit, crit, on-hit, cooldown and damage outputs with `unmodeled_proxy_damage`. Background minion stats describe that separate actor's configured action. No trigger-rate input can supply the missing actor calculation.

For a direct attack such as Ice Shot with Barrage enabled, request `--fields barrage_comparison,skill_use,buff_stats,metrics` with the game pack. Detailed evaluations can include two samples from the same setup. The `without_barrage` pass suppresses Barrage repeats and their automatic empowerment. Explicit empowerment and other sources remain in effect. The `with_barrage` pass is the selected attack. Both report a miss-weighted first hit, expected repeats, direct hit damage per use and attack frequency. The comparison is omitted for periodic instances, triggered attacks, impossible projectile paths and activations blocked by a life cost under Eternal Life.

Read the attack costs from `skill_use` and the activation costs and cast time from `buff_stats[barrage_comparison.buff_id]`. The exact cooldown uses the empowered attack time. Only `recharge_per_second` rounds the timer up to server ticks. Stored uses describe capacity. When recovery is disabled, the timer is omitted and the recharge rate is zero. No rotation or resource sustainability is inferred. Check coverage for missing conditions before interpreting either row. The comparison leaves `combined_dps` and batch evaluation unchanged.

Use `pobr calc -b @build.json --fields hit_breakdown --json` to inspect each hand's `first_hit_stages`. The two bounds (`min`, `max`) follow the same damage type order as the hit. Read them independently.

| Field | Meaning |
| --- | --- |
| `entry` | Settled weapon or spell input. An intrinsic attack can start at zero and supply its range through flat additions. |
| `after_flat` | Input to conversion, including applicable additions from accuracy and life cost. |
| `after_skill_conversion`, `after_global_conversion` | Converted base before adding any gains. |
| `inherent_gains` | Extra damage based on `after_flat`, after redirection and global conversion. |
| `global_gains` | Extra damage based on `after_global_conversion`, after redirection. |
| `after_all_gains` | Converted base plus both gain contributions. |
| `after_scaling` | Damage bounds after multipliers and damage-type restrictions. |

`pre_crit_roll` is the expected roll across those bounds including luck and endpoint selection. The engine applies the selected critical policy before adding eligible `unscalable_phys` to the pre-mitigation result. Repeats and secondary effects do not overwrite the first hit. Older reports and hits with non-finite intermediate values omit `first_hit_stages`. Check coverage and metric availability separately.

The same inspection requests return `source_stats` for remaining packets and optional `source_routes` for inputs handled during resolution. Each original instance maps to a list of distinct typed routes. A `buff_link` identifies its target. The `buff_gem` entry on the host records the resolved target, level and quality used to select its stats. Compare these separately from changes in `buff_stats`. A `needs_input` entry names the missing scenario variable and `displayed_defence` identifies rolls already covered by an item total. Tree grants use `socket_jewel:<graph_id>`. A route records processing even when the value is capped or no eligible target benefits. Check `coverage_gate` independently. Ordinary Rust `eval`, CLI evaluations without sources and batch evaluation omit these records.

Independent skill damage rates appear under `skill_use` as `<damage_type>_dot_dps`. Each contributes once to `combined_dps`. For the same critical averaging as imported builds, set `scenario.apply_crit_average` to `true` when constructing a native build. Ignite overlap also requires `enemy_ailment_threshold` or `enemy_level`.

Full evaluations return optional `skill_use` for the selected action, `flasks` by `equipped_bases` position, `buff_stats` by native effect ID (including uniquely identified granted skills), `self_effects` by effect, `derived_conditions` for scenario conditions automatically enabled by equipped items, skills, passives or vars, and `relevant_conditions` / `relevant_vars` for user-controlled conditions and numeric counters referenced by the current build (without auto-enabling them). Recoup groups use `*_taken_pct` for total percentages by damage type and `*_prevented_pct` for percentages of prevented damage. The common life and mana rates remain in the batch metrics. Only non-default modifiers appear. `self_ailment_duration_mult` covers all ailments and `self_ailment_avoidance` covers shared elemental avoidance. A `_mult` value of 100 means unchanged, `_pct` uses percentage points, `_seconds` measures time and `radius_m` uses metres. `skill_use.strikes_per_use` and `expected_charges_left` are expectations over charge effects and can be fractional. These details are separate from the compact batch metric array.

Imported equipment can carry the preview’s original values in `provenance.rolls`. Replace the entire packet when editing a roll. The engine rebuilds bonuses and reflected lines after each edit, using `provenance.ring` (1–3) and `provenance.reflection` (modifier and source IDs). Reimport older PoB2 codes to populate these fields. Socketed augment scaling requires the matching pack and a complete set of tagged item lines. The importer accepts either raw or fully scaled values and reports unverified modifiers.

## Recalculation benchmark

The [README comparison](../README.md#speed-and-accuracy) used the same 100 private PoB2 exports in two runs on an Intel Core i9-13900 running Linux x86-64. The two processes stayed open. Both used the same sanitized XML per build. We loaded each build and warmed it up four times before timing 11 round trips. We alternated engine order and took the median per build, then the median across builds.

- PoBR used a release CLI and one `serve --stdio` session per build. We requested Combined DPS, life and fire resistance with `eval`, including the coverage verdict.
- [PoB2 0.26.0](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/tree/3d6df1a6600976d50131baa5698e606f31e51db5) used LuaJIT and the headless main calculation pass, `calcs.buildOutput(build, "MAIN")`. We returned the corresponding three metrics over stdio.
- Startup, imports, file reads and UI rendering were outside the timed interval. The engines perform different work and cover different mechanics. We kept partial results in the sample. This measures warm recalculation latency. It cannot establish an overall DPS accuracy ranking.

For an accuracy check, isolate a rule, compare its native input with the client and change one variable at a time. See the [Archmage example](cli.md#check-an-archmage-quiver).

### Replay private builds

[Prepare and freeze the build list](build-benchmark.md#prepare-a-dataset) before replaying private poe.ninja and WeGame archives through the release CLI and a pinned PoB2 checkout. [Compare changing lists](build-benchmark.md#compare-changing-lists) on the same inputs and unchanged labels. Report [source coverage and controlled mechanism tests](build-benchmark.md#measure-feature-support) separately from related calculator agreement, game observations and latency. List the public [mechanism library](../scripts/benchmark_library.py) with `mise exec -- python3 -I scripts/benchmark_library.py`. [Run specific cases or compare the full suite](build-benchmark.md#shared-mechanism-checks) without private captures. After timing, [test individual affix occurrences](build-benchmark.md#per-occurrence-affix-tests) against the frozen archives and compare isolated responses across cohorts. Run the synthetic harness tests with `mise exec -- python3 -I scripts/test-benchmark.py`.

Request `strength`, `dexterity` and `intelligence` to read the same whole attribute points that feed the calculation. For character-sheet armour use `skill_use.armour_before_hit_modifiers` when present, otherwise `metrics.armour`. The latter includes any applicable incoming-hit modifiers.

## Verify and document changes

Use a separate worktree for each writer. In a fresh clone, enable the tracked hooks with `git -C . config core.hooksPath .githooks`. In a shared clone with different hook layouts, scope the setting to the worktree or use `git -C . -c core.hooksPath=.githooks` on each write. Review staged files and commit messages before pushing. If a sensitive value is found, remove it from the outgoing history and rotate any exposed credential. Never paste the value into a report.

On the first push of a branch or tag, the hook scans its entire file tree and all commits outside the destination's published `master` history. It checks annotated tag messages and tagger emails too. Tags pointing directly to trees or blobs get a full scan of the referenced content. If the destination has no `master` or its tip is missing locally, it scans all reachable history. A failed remote lookup stops the push. Existing refs use their previous remote tip.

Run checks for the affected modules while developing. Update this guide or the [user guide](user-guide.md) with interface and workflow changes. Run the complete [PR gate](../.github/workflows/pr.yml) locally before pushing changes to the engine, adapters, packaging or data.

```sh
mise run check
mise exec -- actionlint .github/workflows/*.yml
mise exec -- python3 -I .githooks/scan-hygiene.py tree
mise exec -- python3 -I .githooks/scan-hygiene.py history origin/master..HEAD
git -C . diff --check origin/master...HEAD
```

[The check script](../scripts/check.sh) verifies the locked runtime, runs every Rust workspace test and the example session, builds WASM, typechecks and tests SDK, Worker and Web, then loads the production bundle. It scans the uncompressed data, Web files and native tools. Archives go to `target/delivery/`. In GitHub Actions, [Contribution checks](../.github/workflows/pr.yml) fans out `scripts/check.sh --stage ...` across parallel runners and sharded Rust test jobs behind the `PR gate` check. The [release workflow](../RELEASING.md) packages Linux x86-64 and ARM64 binaries in parallel with verification, verifies all five archives and compares the data and Web game packs byte for byte. Use a manual Release from `master` for website deployments, including RCs.

Repeat runs verify the cached ZIP and installed files before skipping extraction. To unpack again, run `mise run data:prepare -- --force`. The WASM build checks its sources, toolchain, flags and all four published files before reusing a package. Run `mise exec -- scripts/build-wasm.sh --force` to rebuild it or set `POBR_FORCE_WASM_BUILD=1` for a full check. Both stamps default to `target/` (with `POBR_WASM_STAMP` overriding the WASM stamp path in CI) and stay out of the release archives.

For a faster Rust-only rerun, prepare the data first. Use absolute paths because Cargo runs tests from each crate directory. Set `POBR_POB2_SAMPLE_CODE` to a private file outside Git to test import and passive coverage on one real build. This test does not run PoB2. Keep any real build corpus, reports and captures outside the checkout. Public CI runs without them.

```sh
data="$PWD/web/public/data"
POBR_NEXT_PACK="$data/game-pack.json" \
POBR_NEXT_LOCALE_EN="$data/locale-en.json" \
POBR_NEXT_LOCALE_CN="$data/locale-zh-CN.json" \
POBR_NEXT_LOCALE_TW="$data/locale-zh-TW.json" \
mise exec -- cargo test --locked --workspace
```
