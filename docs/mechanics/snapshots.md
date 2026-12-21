# Mechanics: Configuration Inputs and Event Snapshots

A "snapshot" is an explicit current state or single event declared by the user (e.g., this attack is Ancestrally Boosted, or how much Guard remains after a flask). The engine evaluates that exact state without inventing prior combat history. See [Mechanics Contracts](README.md) for the index.

## Configuration and Enemy Settings

Having a config handler ID does not by itself guarantee an effect on output. Key active entry points:

- **Armour Break** (`calc::armour_break::apply_armour_break`): in effective mode, enabling `conditionEnemyArmourBroken` subtracts `multiplierArmourBreak` (or all Armour if blank; floors at `-original_armour` when negative break is enabled). Leftover values do nothing when the toggle is off.
- `overrideBuffBlinded` / `overrideBuffElusive`: percentages clamped to what the character can actually inflict/gain (`calc::blind`, `rules::buff_expander`).
- **Inexorable Critical**: multiplies `SecondsSinceInevitableCrit` by per-second bonus capped at `support_inevitable_criticals_*_cap`, also setting `CritRecently` when `< 4 s` (`calc::crit::apply_inexorable_critical`).
- **Dark Pact / Herald of Ash**: `darkPactSkeletonLife * skeletal_chains_aoe_%_health_dealt_as_chaos_damage` -> base Chaos hit; `hoaOverkill * herald_of_ash_burning_%_overkill_damage_per_minute` -> Fire DoT (`calc::configured_damage`).

`calc_orchestrator::enemy_config::modifiers` overrides enemy level/tier presets via OVERRIDE for all five damage types, three elemental penetrations, crit chance, crit damage, and `enemyPhysicalOverwhelm` (explicit `0` overrides; negatives clamp to `0`; non-finite values ignored; source `EnemyConfig` / `config.<name>`; overridden presets stay visible in `CalculationSession::enemy_hit_mods` breakdowns without contributing).

`enemyDamageType` selects Average, Unspecified, Melee, Projectile, Spell, or Spell Projectile hits for evasion, block, and taken-damage contexts (`calc::taken::HitCategory`; DoT is never a hit). `EHPUnluckyWorstOf` takes worst-of 1/2/4 defensive probability rolls.

Explicit `enemySpeed` (ms between enemy attacks/casts) feeds `EHPSurvivalTime` and serves as fallback hit rate for Cast on Block energy events—it is not a generic EHP multiplier, and omitting it never substitutes PoB2's 700 ms placeholder. DoT defence computes `TakenDotMult` and `DotEHP` using DoT resistances (see [calc-outputs.md](../calc-outputs.md) and [enemy_config.rs](../../crates/pobr-build/tests/skills/enemy_config.rs)). `enemyDamageRollRange` still has no calculation reader.

Enemy level resolves centrally in `skill::mods::resolved_enemy_level` (shared by corpse life and mitigation): explicit caller value -> XML `enemyLevel` Input -> Placeholder -> player level (Normal/Map Boss) or 82 (Pinnacle/Uber), clamped between tier minimum and 85. Corpse life table gives 32,956 at 82 and 36,012 at 85 (Detonate Dead `corpse_explosion_monster_life_permillage_physical = 107` -> 10.7%).

**1.0 config catalog and retirement filtering**: `GameData::effective_config_rows()` (`crates/pobr-gamedata/src/domains/config_options.rs`) exposes all 15 PoBR-owned `config_options/*.json` files (14 `*_config_options.json` including `enemy_encounter_config_options.json`, plus `poe_1_0.json` and 4 restored 1.0 skill controls in `mechanics_config_options.json`: `SecondsSinceInevitableCrit`, `multiplierBoltsReloadedPer8Seconds`, `multiplierBoltsReloadedPer4Seconds`, `configMistRavenCount`) and automatically hides retired `Volatility` controls and `Qimah Seven Pillars` (`questInterlude 2QimahSeven Pillars`) campaign rewards under `poe_1_0` rules.

### Enemy Types, Recent Consumption, and Counters

Enemy-type toggles are `conditionEnemyUndead`, `conditionEnemyDemon`, `conditionEnemyHumanoid`, `conditionEnemyConstruct`, and `conditionEnemyBeast` (never guessed from boss tier; shown only when the build has relevant modifiers).

`multiplierEnduranceChargesConsumedRecently` records Endurance Charges consumed in the past 4 s ([Recently](https://poe2db.tw/us/Recently))—not held or max charges. Nodes `1865`/`15494`/`54934` grant +3% Fire damage per charge and [Flare (`43584`)](https://poe2db.tw/us/Flare) grants +2% extra Fire per charge (4 -> 12% and 8%; missing/0 = none; never infers gain/spend cadence). Implemented in `enemy_type_and_consumption_config_options.json` and `special_mods.json` (`exporter: "absent"`; see [passive_tree_coverage.rs](../../crates/pobr-build/tests/skills/passive_tree_coverage.rs)). Explicit XML `multiplier<X>` Inputs count only once without double-adding Combat/Effective effects (Placeholder defaults still backfill normally).

### This-Use and Recent Events

| State or Source | Static Condition Used |
| --- | --- |
| Consumed Heat | `conditionConsumedHeat` means the selected main skill consumed Heat on this use: Explosive/Cluster Grenades (and mini-grenades) gain extra Fire damage, Incendiary Shot gains Ignite magnitude, and node `64326` grants +15% extra Fire. Heat generators, reloads, triggers, and proxies do not qualify. |
| Empowered-skill killing blow | Node `44424` reads an independent past-8-second kill record (can differ from current skill). Minion deaths in the past 4 s can trigger Onslaught gear (resolved once across multiple sources). |
| Flasks and Remnants | `conditionJustUsedManaFlask` activates Arcane Surge on just-used Mana Flask; `conditionCollectedRemnantRecently` controls past-4-second remnant pickup regen. Neither is inferred from active flask state or remnant creation rate. |
| Glory and Rage | `15606` grants 3% Attack damage per Glory spent in the past 6 s (max 60%). `37484` grants 1 Rage regen/s per full 4 Rage spent recently. |
| Target state | `conditionEnemyInYourStorm` checks whether the target is inside your storm; `conditionEnemyHighAlert` is independent of stealth; armour-retaliation Intimidate requires the enemy to have hit you within 4 s. Effective-mode enemy distance compares against Presence radius at 10 units/metre (boundary inclusive). |

Warcry recovery, nearby enemy death recovery, and minion revival recovery each report per single event; Glory reports per kill or per 2 s per Rare/Unique enemy in Presence; node `39210` Valour requires >=1 qualifying enemy in Presence (no kills/revives/casts per second inferred).

Active Buried Blades count clamps to the highest base cap among usable generators on the active weapon set plus gear/passive cap additions (retaining user input if no generator is confirmed), shared by Rage effect and Shock magnitude.

### Life, Hit, and Target History

- Dirge of Agony (`55048`) reads `conditionHitOnLowLifePast8Seconds` (must already have been Low Life when hit; persists for 8 s even after healing to full; independent Low Life + Hit Recently cannot establish order).
- Molten Flame (`43939`) reads `multiplierEnemyIgnitedByYouSeconds` (cumulative whole seconds you have Ignited this target; overlapping time counts once; +1% Fire damage taken/sec up to 10%, persisting after Ignite ends).
- Unbreakable Shell (`65023`) requires attacker distance strictly `> 6 m` to defend with 150% Armour (strongest-wins with other Armour defence percentages). Crit Armour Break computes per-hand post-hit crit shares weighted by landed hits, shared by flat skill and local weapon break.
- `8478` lets exerted attack hits inflict Impale; Righteous Descent's exerted stage reads `base_skill_exerted_itself`. Impale applied on this hit stores damage and cannot be extracted by the same hit.
- Guard gained after taking a Savage Hit does not mitigate that hit; dodge-roll Guard reads missing ES or sacrificed Life prior to rolling (single-event gains/costs display separately while persistent defence pools read explicit remaining Guard). `Charm<N>RageOnUse` reads missing Rage before use (0 if unusable or max charges insufficient).

### Event-Gained Buff Stacks

Unless noted, the following rules are `exporter: "absent"`, accept current active stacks (unset/negative/non-integer -> 0; clamped to cap), never infer stack generation/refresh/uptime, and have **no in-game test**:

- `gain_X_tailwind_stacks_when_entering_stealth`: enables `multiplierTailwind` ([Tailwind](https://poe2db.tw/us/Tailwind): per stack +1% Movement Speed, +2% Skill Speed, +10% Evasion, +1 pp deflected mitigation; max 10, shared across sources).
- `grant_fear_incarnate_stack_on_culling_enemies`: enables `multiplierFearIncarnate` ([Fear Incarnate](https://poe2db.tw/us/Fear_Incarnate): +10% Culling threshold/stack, max 20; still requires a Culling source).
- `curse_effect_+%_per_dark_whispers_stack`: reads `multiplierDarkWhispers` ([Dark Whispers](https://poe2db.tw/us/Dark_Whispers): +4% Curse effect/stack, max 10; expiry Life/Mana/ES loss unmodelled).
- `gain_druidic_prowess_per_X_rage_spent` (Amor Mandragora): enables `multiplierDruidicProwess` (`BuffTemplates.DruidicProwess` / `BuffDefinitions.druidic_prowess`: max 3 stacks, 10 s, +10% Skill Speed and +3 Rage on spell hit per stack, enabling Rage gain).
- `your_impale_explosions_apply_paralysis` (Target: Maligaro's Workshop): reads `GameConstants` `NeurotoxinMultiplier = 80`, `MinNeurotoxinPercentAppliedPerHit = 1`, `MaxNeurotoxinPercentAppliedPerHitVsUnique = 20` for Spectral Impale Chaos explosion buildup (`<1%` -> 0; capped 20% Unique / 100% else; `KeywordPopups.Neurotoxin` text says `1% per 5% threshold = *20`, a 4× discrepancy—PoBR prioritizes `GameConstants`, **no in-game test**). Enabling `conditionEnemyParalysedByNeurotoxin` applies `BuffDefinitions.paralysed` (`BaseParalysisIncreasedChaosDamageTaken = 20`, 5 s) setting `Condition:Immobilised` / `EnemyImmobilised` and `+20%` Chaos damage taken.
- `enemies_from_which_you_extract_impale_life_regeneration_rate_+%_for_8_seconds_per_impale_extracted` (Lasting Anguish): reads `multiplierImpalesExtractedFromEnemyPast8Seconds` to reduce enemy effective Life regen.
- `offerings_cannot_be_damaged_if_created_recently` (Utmost Offering): reads `conditionSelectedOfferingCreatedRecently` to emit `OfferingCannotBeDamaged` on Offering skills.
- `gain_a_power_charge_when_you_consume_an_elemental_infusion`: reads `infusionsConsumedPerSecond` into `PowerChargesGeneratedPerSecond`. Collected infusion duration reads `GameConstants.BaseInfusionDurationMs = 20000` (20 s, distinct from ground remnant `12000`) scaled by `ElementalInfusionDuration`; retention chance outputs separately; extra/off-color pickup events remain `unmodelled`.
- `Grants Sands of Time` (Quicksand Hourglass, `AscendancySorceress2Notable8`): exposes `multiplierSandsOfTimeSkillSpeed` and `multiplierSandsOfTimeAreaOfEffect` (default 0; client exports omit oscillation peaks/phase).
- `Serle's Grit` (`# to # added Physical Thorns damage per Runic Plate`): exposes `multiplierRunicPlates` (max 4 from `RunicTemperingPlayer.runic_tempering_max_runes = 4`) adding Physical Thorns damage.
- `Keeper of the Arc` (`Alternating every 5 seconds:` / `Take #% less Damage from Hits` / `Take #% less Damage over time`): merges three lines into one mutually exclusive phase mod gated by `configAlternatingDamageTakenPhase` (`NONE` / `HITS` / `DOT`, default `NONE`) so both phases never activate simultaneously.
- `Olrovasara` (max added Lightning equal to enemy Power for 20 s up to cap): driven by `multiplierEnemiesHitPowerPast20Seconds` (default 0) onto weapon-hand `LightningMax`, clamped to the affix's cap (e.g. 500).
- `The Lethal Draw` (bow attacks spending Life Flask charges for added Physical damage): displays per-flask bonus on flask panels (0 under `Killjoy`) and injects the best usable Life Flask's bonus into bow attacks only when opt-in `conditionLethalDrawActive` is enabled.
- `Runic Meridians` (`enable_chakras`) and `Way of the Stonefist` (`ascendancy_hand_wraps`): see [Bonded Modifiers, Tattoo Runes, and 1.0 Item Special Cases](items.md#bonded-modifiers-tattoo-runes-and-10-item-special-cases).

### Companions and Shades

`60992` shares flask Life recovery with each eligible Companion (including Mana-to-Life copies with `47312`), reported per use and per companion before companion recovery scaling or missing-Life caps. `33255` (Emergency Aid, `calc/utility.rs`) reads `conditionCompanionReachedLowLife` and `companionLifeFlaskCharges` to emit `Flask<N>CompanionLifeRecoveryOnLowLife` and `Flask<N>CompanionLifeFlaskChargesOnLowLife`; Reverie's `LifeFlaskRecoveryOnlyToPlayer` blocks both `60992` and `33255`.

Packleader reads `multiplierPackleaderMeleeAttacks` (+6% more Pack Companion damage per recent melee attack, max 30%, scoped to `CreatesPackCompanion` skills without changing count). [Packleader](https://poe2db.tw/us/Packleader) allows distinct packs to coexist; PoBR counts each enabled pack type once without validating shared companion slots or command orders. Werewolf Pack links `WerewolfMinion` (`WerewolfCompanionPlayerSummoned`), calculating count, Presence, and combat stats from `skill_werewolf_pack_size` and quality (**no in-game test**).

Perfect Crime (`1226`) transfers 20% of hit damage to the nearest Shade, reading remaining life from `nearestShadeLife` (clamped to 0 if the build has no usable Shade source—including passive-granted skills—and capped at the highest single-Shade life across usable sources with their supports). When Companion sharing also applies, PoBR deducts Companion Life before Shade Life (**no in-game test** for ordering).

### Automatic Invocations

Ritualistic Rhythm (`11230`) provides one activation opportunity every 2 s at half energy cost. Repeatable invocations pay as many complete casts as stored energy allows (e.g. 500 capacity / 120 per cast -> up to 4 casts per activation = 2/s), still bounded by energy gain rate (0 without an energy source). Game data omits energy-pause duration during triggers; that caveat stays noted.

### Recognized Without an Event Model (`batch: "unmodelled"`)

`special_mods.json` recognizes numerous event/RNG mods as `batch: "unmodelled"` (leaving "unparsed" while staying in the ledger and gap queue—never flipped to `no_effect`/S0): infusion pickup derivatives, Seal gain, Puppet Master, Volatility gain/explosion delay, corpse consumption, charm triggers, random full-charge spikes, Rage retention/loss timelines, spell-hit Hinder chance/duration, while-parrying states, extra projectile on fork, linked-minion Rare-mod inheritance, `Darkness` damage reservation (`darkness_reservation`), `Defiler`, Guided Shrine pulses, Headhunter stolen Rare mods, The Hammer of Faith random non-damaging shrines, The Natural Order random Azmeri Spirit possession, Way of the Stonefist explicit-affix rewrite table, Vestige of Darkness Bodach manifestation, Double Vision alternating reload triggers, Keeper of the Arc 5 s phase timeline, and Olrovasara 20 s enemy-power accumulation.

## Ancestral Boost

`calc/session/preparation::bridge_ancestral_boost` resolves one shared state after buff assembly. Per [game keywords](https://poe2db.tw/us/Keywords), boosted Strikes hit 2 additional targets and boosted Slams gain 30% more Damage and 25% increased AoE. Native `GrantedEffectStatSets` give `ancestral_call_spirit_strike_interval_ms = 5000/3000/1000` (Ancestral Call I/II/III) and `ancestral_slam_interval_duration = 6000/4000/14000` ms (Fist of War I/II/III).

`double_ancestral_boost_effect` doubles only the boost bonus once (Slam: 60% more Damage, 50% increased AoE)—never the whole attack or support penalties. [Ancestral Call III](https://poe2db.tw/us/Ancestral_Call_III)'s `support_ancestral_call_damage_+%_final` is an unconditional 30% less applying even when unboosted. Boost-gated damage/AoE passives read this same state.

Game basis defaults to unboosted. `conditionAncestrallyBoosted=true` or `warcryMode=MAX` selects a boosted attack only when a source exists; `multiplierAncestralBoostElapsedSeconds` checks elapsed time since last boost against the native interval (timer takes precedence over `MAX`; negative/non-finite = not ready; explicit `false` stays unboosted even with Ancestral Cry). Supported across XML (`<Input name="conditionAncestrallyBoosted" boolean="true"/>`), JSON `config_inputs`, and native `Build.config`. Inputs describe a single attack—`AVERAGE` remains unboosted rather than fabricating rotation DPS.

Guided Hand (`4331`, `conditionNextAttackAfterHeavyStunningRareOrUnique`) marks the selected main skill as the next attack within 4 s of Heavy Stunning a Rare/Unique enemy. Spear implicit `local_weapon_implicit_strikes_are_ancestral_boosted_once_every_x_ms = 6000` boosts Strikes with that weapon every 6 s via the same snapshot/cooldown mechanism (both respect explicit boost-off).

[Ancestral Cry](https://poe2db.tw/us/Ancestral_Cry) additionally requires `conditionAncestralCryActive=true` (shares a single boost with Call/Fist—never multiplies). `ancestral_cry_non_skill_physical_to_fire_convert_%` converts 100% Physical to Fire via non-skill conversion; alt quality grants global Fire damage under the buff, while regular quality extends per-charge duration. Triggered attacks (including Volcanic Steps/Eruption), totems/proxies, and unrelated skills do not inherit player boosts (**no in-game test** of timing). Reference basis (`ancestral_boost_snapshots=false`) keeps legacy Strike snapshots and excludes new `absent` Cry/Call III/Slam rules.

## Archon

Shared Archon bonuses require `conditionAffectedByArchon` (default off). Per [Archon Buff](https://poe2db.tw/us/Archon_Buff) (10 s duration, 20 s recovery), `ArchonDuration` and `ArchonRecoveryPeriod` apply `archon_duration_+%`, `archon_delay_expires_x%_faster`, and `archon_no_recovery_period` (Dominion). Invigorating Archon's Movement Speed and Elemental Resistances scale with Archon effect and self buff effect; Energising Archon's conditional recharge-start bonus is not a buff and does not (`exporter: "absent"`). Chance to gain Archon on Command use records the source without enabling the buff.

Nature's Archon has conflicting evidence: keyword text says 25% *more* damage while `ArchonNature` `BuffTemplates` lists `plant_skill_damage_+% = 25` (*increased*)—inherent damage stays deferred until verified.

## Flammability on the Same Target

By default only the current hit counts. Checking "Have you been hitting the same enemy continuously for 8 seconds?" estimates prior-hit flammability contributions from the same skill's hit rate, crit chance, and per-hit flammability (computing each dual-wield hand separately and subtracting the current hit before summing; excluding other skills and targets).

Example comparison (historical `1.0.0.2.5` pack, naked level-95 Witch casting level-20 Fireball: 332.5 non-crit hit -> Ignite chance rises from `0.1%` to `0.67%`; positive values `< 0.01` render as `< 0.01`):

| Single Hit Only | Continuous Hits for 8 s |
| --- | --- |
| ![Single-hit Ignite breakdown](../assets/ignite-single.png) | ![Sustained-hit Ignite breakdown](../assets/ignite-sustained.png) |

## Ground and Charm Events

### Remaining Guard and Cap

`guardAmount` records remaining Guard after taking hits, taking the highest across itself, active charms, and Olroth's Resolve into EHP and Max Hit (multiple Guard grants never add). Default cap is `2 * max_life`; `maximum_guard_is_based_on_energy_shield` switches cap to `2 * max_es` (even if max ES is 0, independent of recoverable ES). Single-use flask Guard appears in `Flask<N>GuardOnUse` without auto-assuming active Guard (see [diagnostics.md](../diagnostics.md) for export-comparison assumptions).

### Olroth's Resolve Guard

[Olroth's Resolve](https://poe2db.tw/us/Olroths_Resolve) (`local_unique_flask_gain_%_of_current_ward_as_guard_when_flask_effect_ends`) grants 10 s Guard from Ward when flask effect ends (event properties stay visible even when unchecked). `olrothGuard` inputs remaining Guard inside that 10 s window (unset/0 = none; does not alter Ward; unscaled by flask effect/quality/duration). `Flask<N>GuardAfterEffect` / `GuardDuration` expose capped values and nominal duration (`exporter: "absent"`, **no in-game test**).

### Beira's Anguish Ignited Ground

Current `UniqueCharmIgniteEnemiesInPresence1` creates 4 s Ignited Ground with 500% of max Life as Fire Ignite source ([keywords](https://poe2db.tw/us/Keywords): 2 m base radius; non-hit ground must build 50% Flammability to Ignite; [current item](https://poe2db.tw/us/Beiras_Anguish) replaced pre-0.3 instant Ignite). Per-charm `IgnitedGroundDuration`, `IgnitedGroundRadiusMetres`, `IgnitedGroundSourceDamage`, `IgnitedGroundIgniteDPS`, and `IgnitedGroundIgniteDuration` display potential even when unchecked, using current max Life (including reserved) and global Ignite magnitude/speed/duration + enemy resistance/damage taken (no hit penetration, crit, attack/spell mods, local supports, or charm quality/effect scaling; **no in-game test**).

`conditionBeiraIgniteActive` explicitly declares an active ground Ignite in combat: `BeiraIgniteDPS` takes the strongest charm, competing via strongest-wins against the main skill's Ignite in `CombinedIgniteDPS` and total DoT (or shown standalone when the main skill cannot trigger it; counted once in Full DPS within shared Ignite limit; cross-source multi-Ignite stacking stays unverified and unsummed; `exporter: "absent"`).

### Consecrated Ground

`calc::consecrated_ground` applies [Consecrated Ground](https://poe2db.tw/us/Keywords): 5% max Life regen/s and 50% reduced curse effect on self (`ground_consecration`). Players declare combat presence via `conditionOnConsecratedGround` / `OnConsecratedGround` (counted once); minions require independent `conditionMinionsOnConsecratedGround` (never inherited from player).

[Sanguis Heroum](https://poe2db.tw/us/Sanguis_Heroum) (`UniqueCharmCreateConsecratedGround1`) gives `4000 ms` duration and `1.4 m` radius (`Charm<N>ConsecratedGroundDuration` / `ConsecratedGroundRadiusMetres`, visible even when unchecked, unscaled by charm effect/quality/duration; never auto-places the player on ground; `exporter: "absent"`). `ConsecratedGroundEffect` is intentionally unread because ground ownership (self vs. ally) is not modeled (**no in-game test**).

## Quivers, Remnants, Volatility, and Combo

### Cadiro's Gambit

`calc::cadiro_arrows` reads `UniquePerandusArrows1` (`each_arrow_fired_gains_random_perdandus_prefix`). Users pick an arrow via `cadiroArrow` / `CadiroArrow` (`0`/unset = none; `1..6`):

| Value | Keyword | Fixed Effect |
| --- | --- | --- |
| 1 | [Crescendo](https://poe2db.tw/us/Crescendo_Arrows) | +6 Chains, 60% increased Damage per prior chain (`skillChainCount`, clamped to capacity; INC, not MORE or extra hits) |
| 2 | [Splinter](https://poe2db.tw/us/Splinter_Arrows) | Splits toward 6 targets |
| 3 | [Reversing](https://poe2db.tw/us/Reversing_Arrows) | Pierces all targets and returns |
| 4 | [Diamond](https://poe2db.tw/us/Diamond_Arrows) | Guaranteed crit (keeps initial hit accuracy check, skips crit evasion reroll, obeys `NeverCrit`), 60% increased Crit Damage Bonus |
| 5 | [Covetous](https://poe2db.tw/us/Covetous_Arrows) | 600% increased Rarity on kill |
| 6 | [Blunt](https://poe2db.tw/us/Blunt_Arrows) | 600% increased Stun Buildup |

Explicit 0/false/invalid clears imported choice. Applies only to in-combat player bow attacks whose selected stat set carries `skill_can_fire_arrows` (never spells, crossbows, minions, proxies, or non-arrow sub-effects). Fixed effects never stack across duplicates; return geometry/timing and drop outcomes are unmodelled (`CadiroArrowReturn` / `CadiroArrowKillRarity` keep provenance without PoB keys; never averages all 6 arrows; `exporter: "absent"`, **no in-game test**).

### Remnant Pickup

`calc::remnant_pickup` separates collector Arcane Remnants mana recovery (`46124`, `remnant_recover_%_mana_on_pickup = 3`, 3% max Mana per pickup—instant recovery, unscaled by duplicate chance, `RemnantEffect`, or recovery rate) from creator Empowering Remnants duplication (`40985`, `created_remnants_have_%_chance_to_duplicate_pick_up_results = 15`, [Empowering Remnants](https://poe2db.tw/us/Empowering_Remnants)).

| Input / Native Multiplier | Meaning |
| --- | --- |
| `remnantPickupsPerSecond` / `RemnantPickupsPerSecond` | Remnants picked up per second by the player (from any creator) |
| `createdRemnantPickupsPerSecond` / `CreatedRemnantPickupsPerSecond` | Player-created remnants picked up per second (by anyone) |
| `remnantPickupMissingMana` / `RemnantPickupMissingMana` | Optional missing Mana before each pickup |

Recovery clamps to explicit missing Mana or unreserved pool (0 at full Mana, explicit 0 missing, or `CannotGainMana`; `NoManaRegen` does not block instant pickup; omitted missing Mana labels "potential recovery" and never enters regen or EHP). Expected intrinsic effect grants per created remnant pickup = `1 + clamp(chance, 0, 100) / 100`; potential grants per skill use = `CreatedRemnantEffectGrantsPerPickup * RemnantsPerUse * (1 + CreatedRemnantReappearCount)` (`Storm's Recollection` sets `CreatedRemnantReappearCount`, assuming all created remnants are collected—never proving pickup, buff magnitude, stacks, or DPS). Saturates overflow safely, clears stale values on explicit 0/false/invalid, and requires combat for event outputs (`exporter: "absent"`, **no in-game test**).

### Volatility Recovery (Pre-1.0 Only)

> **Retired and hidden in 1.0:** `crates/pobr-gamedata/src/domains/config_options.rs` skips `volatility_config_options.json` under `poe_1_0` rules, so these controls and views appear only on pre-1.0 data packs.

`calc::volatility_events` reads Instability (`43944`, `volatility_refresh_%_chance = 25`) and Controlled Chaos (`maximum_volatility_allowed = 30`, replacing the [default 200 cap](https://poe2db.tw/us/Volatility#VolatilityRef) per [0.3.0](https://poe2db.tw/us/Version_0.3.0)). `volatilityExplosionQuantity` (finite positive integer, clamped to cap) gives expected restored stacks `capped_qty * clamp(refresh_chance, 0, 100) / 100`, with optional `volatilityExplosionsPerSecond` (never inferred from attack rate, never looping into infinite refresh chains, never simulating 100 Physical self-damage/stack or Volatile Power; `exporter: "absent"`, **no in-game test**).

### Combo

`calc::combo` displays `ComboMaximum` and `ComboGainPerEligibleEvent` for Combo-consuming skills ([Combo](https://poe2db.tw/us/Combo), e.g. [Tempest Bell](https://poe2db.tw/us/Tempest_Bell) 4, [Mantra of Destruction](https://poe2db.tw/us/Mantra_of_Destruction) 8, Combo Finisher I/II 3/5, Culmination I/II and Vruun's Inevitability explicit max 10). Requirement acts as capacity only when no explicit cap exists (taking max across requirements and max across explicit caps after signed quality on active requirement; compatible supports only).

Describes **one qualifying hit starting from 0 Combo** using global gain modifiers only (never the consumer's own hit rate or Practiced Combo from another group): [Martial Adept (`41751`)](https://poe2db.tw/us/Martial_Adept) `additional_combo_gain_on_hit = a`, `additional_combo_gain_chance_% = p` (0–100%), capacity `c` -> `(1 - p) * min(c, 1 + a) + p * min(c, 2 + a)` (**no in-game test**). Finality (`conditionFinality` / `Finality`) zeroes Combo gain without modeling Finality's other bonuses. No overflow, decay, cadence, consumption, or DPS is inferred (`exporter: "absent"`; reference basis keeps Culmination selected-stack multiplier while omitting the new gain view).

## Resource Generation and Current State

- **Rage**: uses current configured stacks. Ignite-hit, Life-flask-use, and spell-hit Rage generation read explicit per-second event counts and display pre-loss/pre-spend generation. Max-rage-on-hit displays per-event chance (and caps current Rage when triggered is toggled). Recent Rage gain enables ally Rage regen in Presence; Glory-skill max-Rage bonuses check the past-20-second toggle.
- **Glory**: fixed 2-second Glory generation scales with Glory generation multiplier (including when no skill was used in that window).
- **Charges**: use current configured counts. Per-second generation computes from explicit base event counts plus extra-charge chance, adding per-second Power Charge mods separately (base event inputs should exclude panel-computed sources). Wearing relevant gear with `0` elapsed time since reaching max Power Charges drops held charges to minimum; self-Shock uses base magnitude, the 4 s window, and player Shock duration scaling.
- **Kill Streaks & Reaper's Touch**: read current held stacks on the owning actor; actual bonuses depend on game tiers and buff tables. Darkness regen shows base per-second affix generation.
- **Ritualistic Rhythm**: scales qualifying Invocation energy events by user-provided pause fraction while keeping energy/event and auto-trigger cadence rules intact (assuming uniform event distribution over the interval).
