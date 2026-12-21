# Relationship to PoB2: Data Sources and Known Differences

Principles live in [Maintainer Guide — Relationship to PoB2](maintainer-guide.md#relationship-to-pob2). This page tracks the remaining PoB2-derived inputs, deliberate calculation differences grounded in game evidence, and historical row-by-row reference investigations.

Historical `tuned` entries retain their original mechanic analysis only. Current regression checks use [current reference builds](../examples/reference-builds/README.md) against [pinned PoB2](../devs/reference-sources.json); legacy measurements never govern current regressions.

Recording policy: document each intentional difference rule here (or in the relevant [Mechanics Contract](mechanics/README.md) and link it here), and register per-build/stat waivers in `devs/scripts/known-differences.json` pointing `reason` to that doc. Rules missing from the pinned PoB2 exporter carry `exporter: "absent"` and are automatically excluded on reference basis without per-row waivers (see [Reference Basis](diagnostics.md#reference-basis-exporter-rules-and-corpus)).

## Data Provenance and Exit Order

The active target is defined solely by [pipeline/data.lock.json](../pipeline/data.lock.json) (`pobr-data-lock/v3`) and `data/CURRENT`: PoBR downloads RePoE `facts`, `poe2-zh-cn-stats` `locale`, and the pinned `compat_seed`, compiling runtime snapshots and compact bundles locally via `tools/pobr-pack` + `rules/` (see [build-data.md](../pipeline/runtime/build-data.md), [runtime-bundle.md](../pipeline/runtime/runtime-bundle.md), and [Data Status](data-status.md)). Paths below are relative to `data/<version>/`, with shared overlays in `data/overlay-common/` (source in `rules/common/`). `_meta.generator` / `_meta.vendor_commit` preserve provenance; never infer client-fact purity from directory names alone. PoB2 test reference commits live independently in `devs/reference-sources.json`.

### Projected Directly from Client Game Facts

- `tools/pobr-pack` + `rules/policies/` project base items, affixes, stats, skills, levels, and `base/passive_tree.json` + `base/passive_tree_meta.json` directly from client DAT/PSG, supplements, passive-tree CSD, and matching official tree JSON (`official-tree-*.json`), exiting `compat_seed` replay (keeping only `maximum_resistances1` context validation and `apply_to_armour` stat selection in `rules/policies/passive-tree.json`). `ActiveSkills.DisplayedName` drives buff names, `AffectedBy<Name>`, and curse priority (`skill_env::buff_skill_name`).
- Stat sets preserve valueless stats (`base_is_projectile`, etc.) and user-level effectiveness scaling for minion skills.
- `base/skill_gems.json` links `GemEffects` / `GemTags` and `ItemExperiencePerLevel`; `overlay/gem_effects.json`, `overlay/skill_overrides.json`, and `overlay/stat_set_labels.json` project directly from client tables (`rules/policies/{gem-effects,skill-overrides,stat-set-codec}.json`), exiting `compat_seed`. Gem quality lives in `overlay/gem_quality_stats.json`.
- `base/active_skill_types.json`, `base/game_constants.json` (`44` `GameConstants` fields including 5 non-damaging ailment base durations), `base/character_constants.json` (`14` fields from `Character.ot` + `rules/policies/runtime-constants.json`), `base/jewel_radii.json`, `overlay/passive_jewel_slots.json`, `overlay/passive_jewels.json`, `base/jewel_tables.json` (97 pre-parsed `affinities` + 7 raw timeless tables), `base/monster_resistances.json`, `overlay/catalysts.json`, `base/unarmed_data.json`, `base/weapon_types.json`, `overlay/item_granted_skills.json` (`ItemInherentSkills.NoReservation` + `ModGrantedSkills`), `overlay/boss_poise_thresholds.json`, `overlay/totem_varieties.json`, `overlay/base_item_overrides.json` (13 charms + sub-types/socket limits), `overlay/socketables.json`, `overlay/stat_descriptions.json`, `overlay/mod_scalability.json`, and `overlay/{minions,spectres,granted_effect_minions}.json` (41/42 minions, 609 spectres, all `IgnoreMinionTypes` + links; curated policy lists in `rules/policies/actors-*.json`) all project directly from client `facts` via `tools/pobr-pack`. Trigger configs compile directly in `crates/pobr-gamedata/src/domains/trigger_configs.rs`. Any remaining engine-embedded tables are guarded by `crates/pobr-data/tests/no_embedded_data.rs`.

### Frozen Inputs and Exit Priority

Under v3, `tools/pobr-pack` reads **only 3 files** from pinned `--compat-seed` (`handoff/rollback-0.5.5.4.2-20261101`): `generated/special_vendor.json` and `overlay/trade_catalog.json` (copied verbatim via `COMPAT_SEED_FROZEN`) plus `overlay/uniques.json` (baseline seed). All other frozen engine presets/rule tables live inside PoBR's `rules/engine/` (5 files) and `rules/common/`. The historical frozen inventory is recorded in RePoE's [`release/0.5.5.8/frozen-inputs.json`](https://github.com/ackness/repoe/blob/master/release/0.5.5.8/frozen-inputs.json).

**Ordered by calculation impact, not file size.** Parser rules and config semantics belong to PoBR; facts migrate when verifiable client inputs exist, and compatibility members follow [Registered Compatibility Sources](data-architecture.md#registered-compatibility-sources). Frozen count is not a blind zero-debt target—each item is weighed on real maintenance need.

| Priority | Input (Current State) | Calc Impact | Ownership and Exit Path |
| --- | --- | --- | --- |
| 1 | `rules/engine/overlay/mod_parser_rules.json` (in-repo frozen), `generated/special_vendor.json` (`compat_seed` frozen) | Every modifier line on every build | PoBR: migrate to native Rust parser/special rules (new parsing already goes solely into Rust rules / `rules/common/special_mods.json`) |
| 2 | `rules/engine/overlay/skill_stat_map.json` (in-repo frozen; `global` + Curse/Debuff/MinionLife/SkillData/Flag migrated to Rust, 360 `per_stat_set` entries left) | All skill stat -> modifier mappings | PoBR: prune dead entries and migrate into `crates/pobr-rules/src/rules/skill_stats.rs` (keyed by game stat ID, queried ahead of extracted maps) |
| 3 | `rules/engine/overlay/config_options.json` (in-repo frozen) | Config conditions/values (`if*`/`tooltip` = UI visibility only) | PoBR: migrate to native config semantics (15 PoBR-owned JSONs in `crates/pobr-gamedata/src/domains/config_options/` already compile in) |
| 4 | `rules/engine/base/enemy_presets.json` (in-repo frozen) | Enemy presets | PoBR: own simulation presets; numeric constants can project from client tables |
| 5 | `rules/common/buff_definitions.json`, `rules/engine/overlay/curse_priority.json` (in-repo frozen) | Aura, buff, and curse selection | PoBR native buff/curse rules or RePoE `BuffDefinitions` facts |
| 6 | `rules/common/high_precision_mods.json` (in-repo frozen) | Modifier aggregation precision | PoBR-owned rule (`mod_scalability.json` already exited `compat_seed`) |
| 7 | `rules/policies/actors-{minions,spectres,minion-links}.json` curated lists, legacy `mod_list`, limits, `spawn_location`, and skill links (exited `compat_seed`) | Minion and spectre selection | PoBR/RePoE: stats/skills/tags/weapons/`ignore_minion_types` project from `facts`; expanding catalogs or replacing legacy `mod_list` requires client/empirical evidence |
| 8 | `overlay/uniques.json` (`compat_seed` baseline + `facts`/curated projection) | Unique roll/variant templates (imported item text bypasses this) | `pobr-pack` projects 3 table-driven diamond jewels + 10 curated 1.0/Abyss uniques (448 total); 435 baseline uniques stay on `compat_seed` (client has no server-side `Unique -> Base/Mods/Rolls` table) |
| 9 | `overlay/trade_catalog.json` (`compat_seed` frozen) | None (trade & crafting UI only) | RePoE/`pobr-pack` projection from client `Mods`/`BaseItemTypes` + crafting facts |

`data/overlay-common/{local_mods,special_mods}.json` are PoBR-owned rules (kept byte-identical with `rules/common/` via `v3_lock.OWNED_SHARED`). See [Domain Status](data-status.md#domain-status) and [Quality Targets and Domain Exit Criteria](data-architecture.md#8-quality-targets-and-domain-exit-criteria) for remaining edge diagnostics, and [Modifier Audit](../pipeline/README.md#modifier-audit) for parser cross-checks. For `buff_definitions`, RePoE's [buff source reconciliation](https://github.com/ackness/repoe/blob/db7f3d5d129d82e5788990658795d5a4ad15a4df/RePoE/docs/buff_source_reconciliation.md) found upstream caller/defence/reservation shifts across seven contexts, keeping `guard_eligible=false` and runtime definitions unchanged.

## Known Deliberate Differences

### Boss Poise Thresholds

Boss poise reads the active game table (`overlay/boss_poise_thresholds.json`, generated by `tools/pobr-pack` via `rules/policies/boss-poise.json`) rather than vendor presets. On historical 0.5.5.4.2 Xesht (`MonsterVarieties` row 1946), `PoiseThreshold = 1700` (17×) vs. pinned PoB2's 838% MORE (9.38×), making PoB2 buildup `17 / 9.38 = 1.812×` higher on Pinnacle/Uber (Map Boss mode `313` matches 213% MORE; no separate Uber variety exists in exports). Affects Heavy Stun, Freeze, and Electrocute separately from Unique rarity's 6×.

### Leech

Per the [0.5.0 patch notes](https://www.pathofexile.com/forum/view-thread/3932540), only a single fastest leech instance applies per resource at a time, with a 1-second base duration ([game keywords](https://poe2db.tw/us/Keywords)) and no 10%-of-pool per-instance cap. Pinned PoB2 still stacks instances, enforces a per-instance pool cap, and applies "increased amount ... Leeched" to max rate—producing intentional differences on `LifeLeechGainRate` / `ManaLeechGainRate` (default 20%/20%/10% max-rate caps remain compatibility conventions; **no in-game test**).

### Imported Rune Text

PoBR trusts the item's printed text rather than overwriting it from a rune lookup table as PoB2 does. Merged same-stat runes on one item stay one line: e.g. tuned Infernalist Comet's `"45% less maximum Life"` evaluates as `0.55×`, whereas PoB2 multiplies separate `15%` and `30%` runes (`0.595×`).

### Strongest-Wins Duplicate Curses

Per [Curse](https://www.poe2wiki.net/wiki/Curse), duplicate curses do not stack and the strongest post-support copy wins (`skill_env::buff_specs::curse_strength`), whereas PoB2 prioritizes aura sources via a fixed table (e.g. tuned Acolyte Decompose: Doedre's Undoing `-58` Chaos resist beats Blasphemy `-31`).

#### Ribrattle Enfeeble and Defences

Ribrattle carries its own 3-curse cap (`EnemyCurseLimit = 3`) and native monster Enfeeble (`accuracy_rating_+% = -60`, `base_skill_buff_damage_+%_final_to_apply = -60` with no separate Unique-target line -> `-30%` Accuracy and `30% less` Damage on Pinnacle). Pinned PoB2 applies player curse limits and restricts damage reduction to non-Uniques, underestimating EHP (2026-11-03 Smith of Kitava XML `ff6431...`: `2,012,602` vs. `871,516` with `raiseSpectreEnableCurses` off; see `crates/pobr-build/tests/skills/minion_curses.rs`).

### Corpse Explosion Damage Types

Typed `corpse_explosion_monster_life_{permillage,%}_<type>` stats determine damage type, and untyped `corpse_explosion_monster_life_%` (Fiery Death) deals Fire damage per its text (`skill_stats::corpse_explosion_damage`); PoB2 treats it as Physical.

### Witchtoad Spawn Rate and Costs

Doedre's Undoing spawns one Witchtoad every 0.25 s per cursed ground (`patches * 1000 / interval = 8/s` for 2 patches, independent of cast speed; `skill_stats::granted_skill_modifiers`), whereas PoB2 scales spawn interval with cast time unboundedly. Archmage adds Mana/Life cost directly to Dark Consequences, billed at explosion cadence (`199 * 8 = 1,592` Life/s vs. PoB2 `2.14/s -> 425.86`).

### Frozen Witchtoad Cadence

In the 2026-10-26 frozen corpus, `blood-mage-03/04/06/08/10` and `chronomancer-04` selected Dark Consequences (`8/s`): after factoring out oracle cast-speed scaling, all five Blood Mage `TotalDPS` values agreed within 1.5%.

### Focus Gem-Level Scaling

Instruments of Power ("50% reduced bonuses gained from Equipped Focus", [wiki](https://www.poe2wiki.net/wiki/Instruments_of_Power)) halves Focus `+# to Level of all X Skills` with a floor of `+1` (`+2 -> +1`, `+1 -> +1`, `skill::resolve::scale_slot_gem_property_bonuses`). PoB2 skips halving gem levels on Focus.

### Bonestorm Hit Rate

[Bonestorm](https://poe2db.tw/us/Bonestorm) conjures one spike per cast while channeling (max 20) and releases all on end: PoBR counts 1 hit/spike = cast rate (assuming all spikes hit, **no in-game test**), whereas PoB2 at default `BonestormStage = 0` counts 1 hit per `0.3 s` min channel (`3.33/s` vs. PoBR `11.96/s`).

### Withered Inflictor Ownership

"Minions have 10% chance to inflict Withered on Hit" routes strictly to minions—without a player source, Presence source, or spawned minions, configured Withered stacks do not apply (`calc/withered.rs`), whereas PoB2 credits the player directly.

### Reservation-Free Item-Granted Skills

Skills granted by Lament / Portent / Absent Amulet carry `ItemInherentSkills.NoReservation` (projected to `overlay/item_granted_skills.json`). PoBR identifies a matching leading ordinary socket group (same granted level, 0 quality, uncorrupted) as that same granted skill, waiving reservation (including support adders, matching sceptre `reservation_multiplier = -100`; **no in-game test**) and applying granted-skill downscaling ([Gem Levels, Quality, and Granted Skills](mechanics/items.md#gem-levels-quality-and-granted-skills); `calc_orchestrator/granted_skills.rs`). Other item-granted reserving skills (e.g. chest-granted Blink) likewise reserve once instead of twice as in PoB2 (`60` vs. `120`).

### Rain of Arrows and Hailstorm Rounds

Rain of Arrows (`crates/pobr-calc/src/calc/rain.rs`) combines `rain_of_arrows_delay_per_arrow` (0.08 s scaled by Projectile Speed) and `rain_hit_delay_ms` (0.12 s): every `ceil(0.12 / arrow_interval)`th arrow hits, capped per rain by `ceil(N / step)` (e.g. `6.25/s` at base speed vs. PoB2's `8.33/s` ignoring projectile speed). Hailstorm Rounds (`rain_hit_delay_ms = 200`) similarly hits every `ceil(0.2 * firing_rate)`th drop folded through reload cycles (`perform::fill_crossbow_reload`). Both assume uniform spacing and 100% target overlap (**no in-game test**). Reference basis (`on_reference_basis()`) uses PoB2's formula (`min(firing_rate, 5)` for Hailstorm).

### Periodic Hits

Orb/storm intervals read game stats independent of cast speed (`crates/pobr-calc/src/calc/periodic.rs`, `rules::spell_hits::modifiers`): Ball Lightning (`200 ms`), Solar Orb (`1400 ms`), Firestorm/Icestorm (`200 / 150 ms` drop with `150 ms` hit lockout), Thunderstorm (`350 ms` hit with `500 ms` per-enemy lockout, ignoring random variance). Duration-limited storms scale uptime by `min(duration * uses_per_sec, instance_limit)` (max 1; disabled on reference basis via `periodic_uptime = false`; **no in-game test**).

### Channel-and-Release Cycles

Channeled attacks (Detonating Arrow, Supercharged Slam, Perfect Strike, Gathering Storm, Snipe, Shield Charge; `crates/pobr-calc/src/calc/channel.rs`) model one cycle as `max(min_channel, start_lock * attack_time, stages * attack_time) + release_duration` (`ChannelStages` / `skillChannelStages`, defaulting to max stages; Supercharged Slam uses its fixed 850 ms row time; Shield Charge uses 1300 ms min channel; Plasma Blast `ChannelTime` excludes release ratio and crossbow `ReloadTime`, whereas PoB2 folds reload into `ChannelTime`; **no in-game test**).

### Average Hit vs. DPS Display

Skills with `base_skill_show_average_damage_instead_of_dps` (Grim Pillars, Lightning Warp, Living Bomb, Volcano, Incinerate, Rake, Parry, Raise Shield, etc.) still report per-second `CombinedDPS` (hit DPS + DoT DPS + Culling) in PoBR, whereas PoB2 substitutes average hit damage and drops its own DoT. Vivid Stampede (`skill_triggered_on_hit_while_have_vivid_stag_wisps`) estimates 1 stag per weapon attack pending wisp modeling.

### Skills Missing Event Frequencies

Repulsion Wave, Shield Wave, Combust, and Caltrops retain `AverageHit` while outputting `ActionRate = 0` and `TotalDPS = 0` when trigger cadence is unmodelled (`caltrops_on_dodge_X_triggers = 3` defines layout timing, not dodge rate; `CombinedDPS` never falls back to average hit; **no in-game test**).

### Damage and Accuracy Precision

PoBR retains floating-point precision on damage ranges and hit chance, whereas PoB2 rounds min/max damage to integers and hit chance to whole percentages before multiplying—causing >5% relative diffs on low-damage synthetic fixtures (e.g. Makeshift Crossbow sweep: `IceShards`, `ShockburstRounds`, `PermafrostBolts`, `RapidShot`, `ArtilleryBallista`, `SiegeBallista`; **no in-game test** of internal game rounding).

### Non-Weapon Attacks and Third-Strike Exposure

Bursting Fen Toad, Conductive Runes Explosion, Blood Explosion, and Repulsion Wave carry `Attack` / `NonWeaponAttack` without `global_always_hit` and check accuracy normally (PoB2 omits the attack flag; **no in-game test**). Primal Strikes' 50% Exposure lives on `PrimalStrikesFinalPlayer` (third strike) and is not assumed active on earlier hits as PoB2 does.

### Non-Damaging Effects

Stat sets tagged `base_deal_no_damage` (Conductive Runes placement, Rolling Slam, Spearfield, Tempest Bell primary, Hollow Focus Bells) evaluate to 0 in PoBR whereas PoB2 may compute weapon/added damage ([Hits, Skill Types, and Non-Damaging Effects](mechanics/offence.md#hits-skill-types-and-non-damaging-effects)).

### Cooldowns and Zero-Ammo Skills

Black Powder Blitz obeys level-row cooldown and Requiem obeys `crossbow_skill_has_no_ammo` (skipping reload cycles), differing from pinned PoB2 defaults.

### Totem Placement Time

Totem placement uses the summoning skill's own `cast_time`: Spell Totem (`SummonMetaTotemSpellTotemPlayer`) is `500 ms` and Shockwave Totem is `600 ms`; PoB2 uses `600 ms` for Spell Totem.

### Zero Equipment Attribute Requirements

The Vertex (`global_equipment_no_attribute_requirements`) zeroes all equipment/weapon attribute requirements while preserving gem/support requirements; PoB2 misses this line.

### Granted-Skill Attribute Requirements

Item-granted skills (and their matched ordinary groups) use attribute requirements only to downscale granted level ([Gem Levels, Quality, and Granted Skills](mechanics/items.md#gem-levels-quality-and-granted-skills)), never inflating character `ReqStr`/`ReqDex`/`ReqInt` (`calc_orchestrator::requirements::requirement_snapshots`); PoB2 counts them as socketed gems.

### Energy Trigger Rate

PoBR models energy-driven Cast on Critical (`crates/pobr-calc/src/calc/energy.rs`) instead of falling back to the spell's own cast rate like pinned PoB2 (which lacks an Energy model):
- Max energy: `10` per `0.1 s` base cast time (`total_cast_time_+_ms` counted double per Energy keyword, e.g. Comet `300`).
- Energy per crit: `100` centienergy/power × enemy power (Unique = 20) × `pre_mit_crit_dmg / enemy_ailment_threshold` (linear, uncapped assumption) × `energy_generated_+%`.
- Source selection: fastest-filling self-used non-triggered non-persistent player skill (max 6 preselected); **0 trigger rate & 0 DPS** (keeping single-hit damage and emitting `missing_source`) if no source exists (`on_reference_basis()` keeps PoB2 own-rate fallback).
- Trigger rate: `source_crits_per_sec / ceil(max_energy / energy_per_crit)`, discarding overflow on auto-triggers and weighting half-refunds (`EnergyRefundHalfChance`). **No in-game test.**

### Other Energy Families

Cast on Elemental Ailment, Cast on Block (`25` per block), Cast on Minion Death (`50` per power), Cast on Dodge (`2` per metre over `DodgeRollDistance`, base `4.6 m`), Spellslinger (`0.2` per `10 ms` self-cast use time, `500` reservoir), and Elemental Invocation (`500` reservoir + `5`/quality) follow the same framework (`skill_env::triggers::energy_trigger_modifiers`, `calc::energy::apply_energy_trigger`). Elemental events include Ignite (ratio-scaled), Shock (`1`/power), and Freeze (`10`/power)—not Chill. Level-20 gems carry 57% increased Energy (68% for Elemental Invocation); meta supports scale the meta gem without needing payload compatibility.

### Energy External Event Inputs, Approximation, and Outputs

`config_resolve::resolve_config` reads `energyIncomingHitRate` (falling back to explicit `enemySpeed` as `1000 / ms`; explicit `0` stops), `energyMinionDeathsPerSecond`, `energyMinionPower` (default 1), `energyDodgeRollsPerSecond` (disabled by `CannotDodgeRoll`), and `energyInvocationUsesPerSecond` (default as-ready, bounded by cooldown/ticks and `floor(cap / cast_cost) * uses_per_sec`). Missing sources or blocked mechanics produce **0 trigger rate / 0 DPS** with `at_own_rate: false`, `source: null`, and `missing_source` (`SkillTriggerRate`/`TriggerRateCap` breakdowns explain the missing input; `energy_config_options.json` gates the 5 inputs by stable meta `if_skill`). Barrier Invocation and Cast While Channelling sustained throughput remain unmodelled (CwC reports `ChannelTimeToTrigger` only). **No in-game test.**

### Totem Counts and Stacks

Totem-used skills (`UsedByTotem`/`SummonsTotem`) count as "have a Totem / summoned recently" without setting player `CastSpellRecently`/`AttackedRecently`, defaulting to 1 summoned totem unless configured (never auto-assuming `ActiveTotemLimit`; see [Totems and Ballistae](mechanics/minions.md#totems-and-ballistae)). PoB2 assumes max totems while missing level-scaled `base_number_of_totems_allowed` and zeroing Spell Totem Ignite stacks.

### Charged Staff Consumed Charges

Charged Staff grants Lightning attack damage to Quarterstaff attacks per removable Power Charge (`current - min`, capped at max Power Charges; `skill_stats::player_buff_modifiers`), without letting One with the Storm exceed max Power Charges or apply to non-Quarterstaff attacks as PoB2 does.

### Non-Spell Auras

Auras like Purity of Fire lack `Spell`, so spell crit damage does not apply to them (PoB2 erroneously flags `spell = true`).

### Crystalline Phylactery

Lich's Crystalline Phylactery doubles socketed basic jewels ([Import and Build Structure](build-model.md#import-and-build-structure)) and is excluded from The Adorned; PoB2 misses its doubling line and erroneously applies The Adorned.

### Bear Form Armour

Bear Form grants `10 * level` Armour and applies 30% Armour to elemental damage (`crates/pobr-calc/src/calc/bear_form.rs`, `Shapeshift + Bear`); PoB2 adds an extra `+10` (`10 + 10 * level`).

### Predator's Mark and Summoned Wolves

Pounce's Predator's Mark counts active Presence minions (`MinionPresenceCount`, excluding wolves not yet summoned on target death). Explicitly selecting `WolfPounceSummonWolfPlayer` spawns 1 wolf (2 vs. Unique, per `skill_cross_slash_triggered_summon_+_wolves_if_unique`) rather than assuming the 6-wolf cap. Support-granted minions (Living Lightning) spawn only when the support is compatible with a host active skill in the group.

### Minion Pact and Presence

`MinionPresenceCount` counts every spawned minion including uncapped companions like Rhoa Mount (enabling Minion Pact's 35% more damage; PoB2 skips minions without a cap stat). Neither engine yet checks whether the minion has enough Life to drain.

### Wolf Pack Count

Wolf Pack summons `skill_wolf_pack_size` wolves (3/5/6 at levels 1/18/20) all counted in Presence (**no in-game test**), scaling Licking Wounds (`55375`). `ActiveMinionLimit` defaults to 1 for uncapped active minions (PoB2 reports 0).

### Enemy Extra Chaos Damage

Evergrasping Ring (`enemies_in_presence_non_skill_base_all_damage_%_to_gain_as_chaos`) grants extra Chaos from *all* enemy damage types (`calc::ehp::assemble_enemy_damage`) and scales with ring-effect multipliers (Mystic Attunement, Ingenuity, Kalandra reflection); PoB2 scales only Physical damage and misses ring-effect scaling on nested `EnemyModifier`.

### Strongest Blind Effect

Skill/support `blind_effect_+%` (e.g. Blind II) uses strongest-wins across enabled player/minion skills (`skill_env::strongest_skill_blind`) plus player global Blind effect, rather than summing every socketed Blind II copy across five skills as PoB2 does.

### Lowest Elemental Resistance

`enemies_in_presence_elemental_damage_resisted_by_lowest_elemental_resistance` is an enemy property applying to hits, DoTs, and ailments (`calc::offence::enemy_resist_final`; the separate hit-only wording applies to hits only). PoB2 restricts both to hits (**no in-game test**).

### Dark Effigy Hits and Poison

Vile Effusion fires per distinct Chaos DoT type on the target ([Dark Effigy](mechanics/offence.md#dark-effigy)) and can inflict Poison when supported by Poison II (`crates/pobr-build/tests/skills/dark_effigy.rs`; PoB2 reports 0 Poison DPS).

### Active Charms vs. Reference Basis

Rite of Passage's Bear spirit (`SpiritOfTheBearPossessedPlayer` +20% max Life, `SpiritPossessedStrPlayer` 20% reduced damage taken from `base/mods.json`) applies in native game basis while being excluded on reference basis (`exporter: "absent"`).

## Row-by-Row Reference Differences in the Frozen Corpus

The notes below preserve historical analyses from retired pre-1.0 frozen corpora. `devs/scripts/known-differences.json` currently has `differences: []`; any new current-season waiver must bind build, stat, and decoded XML SHA-256 individually.

- **Blind, totems, and hit pools**: frozen `amazon-02` evasion/deflect (`55%/16%` vs. `58%/18%`) came from PoB2 triple-counting Blind II on Pounce; Spell Totem cap (`3` vs. `2`) and cast time (`0.5 s` vs. `0.6 s`) differed from exporter fallbacks; Runic Tempering requires active Runic Plates; Blood Mage03's oracle EHP suffered floating-point life residue after lethal damage.
- **Unresolved Storm Mage Life (`Lich02`)**: level-38 gem / level-76 Storm Mage gives `4729 * 3.13 = 14,801.77` Life vs. PoB2 `12,582` (subtracting 15% monster ES). Because `energyShield` conversion comments come only from vendor extraction, this remains open without altering the formula or waiving it.
- **Granted-skill requirements and item sources**: 23 frozen top-ten attribute diffs came from amulet-granted skills; `Witchhunter10` Megalomaniac `Leather Bound Gauntlets` (`51446`) was missed by the exporter; `Infernalist03` kept printed `45% less Life`; four Warbringers used configured totem count.
- **Finite flask recovery and Ignite**: five frozen Pathfinders kept finite `Flask1RecoveryPerSecond` separate from passive regen; `Shaman08` Flame Wall enabled Spark Ignite where the exporter read totem cap `BASE` instead of `OVERRIDE`.
- **Cancelling diffs (`Tactician06`)**: PoB2 included Watch How I Do It weapon sharing while missing planted Banner damage on the selected wolf; prior apparent agreement was two errors cancelling out.
