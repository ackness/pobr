# Mechanics: Ailments, Stun, and Enemy Debuffs

Damaging ailments, Chill/Shock/Freeze, Stun, Pin, poise, Armour Break, and on-hit effect views. See [Mechanics Contracts](README.md) for the index and [pob2-differences.md](../pob2-differences.md) for PoB2 differences. These views describe a single calculation snapshot rather than a timeline simulation of application, consumption, and re-application.

## Damaging Ailments

Potential simultaneous stacks for Bleed, Ignite, and Poison are estimated as `hit_chance * inflict_chance * duration * hits_per_second`. Duration applies duration scaling (including `EnemyAilmentDuration`) and enemy debuff expiration rate first, then divides by ailment-faster multiplier: "Damaging Ailments deal damage #% faster" finishes the same total damage sooner without increasing total damage (`calc/perform.rs`, labeled `faster /N` in breakdowns).

Calcs reads inputs emitted directly by the ailment pass without recalculating damage:

- Chances (`%`): `IgniteChancePerHit`, `BleedChance`, `PoisonChance`, `ShockChance`. Ignite reports pre-stack-filtering chance; Bleed and Poison report hit-weighted final chance across hands (ineligible hands contribute 0).
- Per damaging ailment: `Duration` (seconds), `EffMult` and `MagnitudeEffect` (multipliers), `RollAverage` (percentile `%`), `StacksMax`, and `StackPotentialPercent` (uncapped `%`; falls back to max stacks when hit rate is absent).
- Source ranges: `Ignite{Fire,Cold,Lightning}{Min,Max}`, `BleedPhysical{Min,Max}`, `Poison{Physical,Chaos}{Min,Max}`—non-crit hit damage after ailment buildup scaling, before high-roll stack selection.

Except for chance and max stacks, global ailment views use the last eligible hand's inputs while `StacksMax` reads the merged cap and DPS reads each hand's real contribution. Absent ailments report 0. Derived breakdowns reuse the exact same inputs and enemy mitigation terms and must reproduce the displayed value. `ShockChance` still uses the non-crit source approximation; `FreezeBuildupPct` is Freeze buildup `%` per point of damage (not an alias for `FreezeBuildupAvg`).

### Guaranteed Weapon Poison and Unlimited Stacks

Splinter of Lorrata's `local_poison_on_hit` forces 100% poison chance on hits with that weapon (`PoisonChance OVERRIDE 100`), and `local_hits_with_this_weapon_ignore_poison_limit` removes the poison stack cap for that weapon. Both read only the originating hand (never spells, non-weapon attacks, the other hand, or minions). `CannotPoison` still wins, and guaranteed poison never enables ineligible damage types ([item text](https://poe2db.tw/us/Splinter_of_Lorrata) and native stats).

Unlimited stacks still estimate active instances from application rate and duration, but because every instance applies, they use average damage rolls and normal crit weighting without high-roll overflow filtering (falling back to 1 instance when hit rate is missing). Alternating attacks split application rate 50/50 per hand; simultaneous dual-wield uses full rate per hand. Unlimited sources add onto capped sources (which keep their own cap); Full DPS splits by hand, preserves the cross-skill finite cap pool, and still respects the global DoT cap.

In JSON, `max_stacks` / `PoisonStacksMax` uses finite `0` for an active uncapped ailment (rendered as `∞` in Calcs); default `0` with no ailment does not mean unlimited. Arakaali's hit damage per poison on the enemy stays unsupported rather than feeding estimated poison stacks back into hits.

### Incision

Per the [Incision keyword](https://poe2db.tw/us/Incision) (`incision_debuff`, `MaxStacks = 10`), each stack grants +10% chance to be inflicted with Bleeding on hit (up to 10 stacks) and all stacks clear when Bleeding is inflicted—never permanent Bleed chance or auto-max stacks.

In effective mode, PoBR reads `multiplierIncisionStackCount` into enemy `Multiplier:IncisionStack` (max 10). `calc::setup_env::apply_enemy_incision` adds `10 * stacks * max(0, 1 + IncisionEffect_INC / 100)` to enemy `SelfBleedChance` (capped at 100%) only when the player has `Condition:CanInflictIncision`; removing the source ignores leftover config stacks. `apply_X_incision_on_hit` maps to inflict capability and `incision_effect_+%` scales per-stack chance (matching pinned PoB2, so no `exporter` flag; scaling behavior has **no in-game test**). Thousand Cuts' 2% Physical damage taken per stack and Bleed magnitude vs. Incised enemies read the same stack count without `IncisionEffect`. Config represents stacks *already present before this hit* (see [limits_reservation.rs](../../crates/pobr-build/tests/skills/limits_reservation.rs)).

Crimson Assault overrides base Bleed duration to 1 second before duration INC/MORE and faster-damage scaling across single-instance DPS, retained inputs, and source views. Shattering Spite's `active_skill_damaging_ailment_effect_+%_final` applies `-50%` via ailment effect without inferring Bloodstone Lance count or conditional leech (omitted in the pinned exporter, so disabled on reference basis).

## Chill, Shock, and Freeze

When the user marks the enemy Shocked in effective mode without an explicit magnitude source, PoBR applies the game's default 20% increased damage taken scaled by attacker and target magnitude modifiers (e.g. Power Conduction 25% increased -> 25%), representing a player-applied snapshot (external Shocks should set final magnitude). Explicit `ShockVal` (including `0`), `ShockBase`, `ShockOverride`, or `ShockMinimum` suppress the default. Enemy Shock uses `EnemyShocked` (never player `Shocked`), and recent events/chances/stacks never auto-declare an enemy Shocked (`base/game_constants.json`, [Shock keyword](https://poe2db.tw/us/Keywords)).

Non-player base durations (`GameMechanicsConstantsDef`, [game keywords](https://poe2db.tw/us/Keywords)) are 8 s for `ShockDuration` and `ChillDuration`, and 4 s for `FreezeDuration`. `calc::ailment::ailment_duration_terms` computes `base * (1 + duration_INC / 100) * MORE * enemy_debuff_duration_mult`, summing attacker `Enemy<X>Duration` / `EnemyAilmentDuration` / `EnemyElementalAilmentDuration` and target `Self*` equivalents (`shock_duration_+%`, `chill_duration_+%`, `lightning_ailment_duration_+%`, `cold_ailment_duration_+%`, `freeze_duration_+%`, `chill_and_freeze_duration_+%`, with `support_pure_shock_shock_duration_+%_final` and `active_skill_freeze_duration_+%_final` as MORE). Durations display only when the selected hit can inflict the ailment (non-zero Shock chance; Cold hit without `CannotChill`; `FreezeBuildupAvg > 0` or direct opening-blow Freeze). PoB2 has no `FreezeDuration` output.

Chill and Shock magnitude multiply attacker and target factors (`calc::ailment::effect_mod_factors`: attacker `Enemy<X>Magnitude`/`AilmentMagnitude` × target `Self<X>Magnitude`/`AilmentMagnitude`, each floored at 0; displayed as `ChillEffectMod` / `ShockEffectMod`, neutral 1). The attacker factor blends by crit fraction `c`: `(1 - c) * factor + c * factor_with_CriticalStrike` (`c = 0` under `AilmentsAreNeverFromCrit`), so crit-only magnitude mods scale only the crit share. Source damage keeps the single non-crit/crit average approximation (**no in-game test**).

`FreezeBuildupAvg` is average `%` of Freeze threshold built per landed hit: crit-weighted post-mitigation freezable damage × `FreezeBuildupPct` × target `FreezeBuildup` / `ImmobilisationBuildup` multipliers (default Cold; `<Type>CanFreeze` adds types like Pinnacle of Power; `calc::ailment::freeze_buildup_terms`, sharing Heavy Stun's post-mitigation damage; 0 if non-hit or `CannotFreeze`).

"Freezes targets with Opening Blows" (`local_always_freeze_on_opening_strike` and hand aliases) evaluates against Full Life enemies, weighting landed hits by hand into `EffectTerms.opening_blow_freeze_chance`, using `GameConstants.FreezeDuration` (4 s) + standard duration modifiers while keeping Freeze buildup and enemy-frozen config independent.

`active_skill_hit_damage_freeze_multiplier_+%_final` supplies attacker MORE buildup; Freezing Mark's `freezing_mark_hit_damage_freeze_multiplier_+%_final` supplies target MORE. Breakdowns preserve `FreezeSourceHitAverage`, `FreezeBuildupPerDamage`, `EnemyFreezeBuildupMultiplier`, duration terms (`BaseAilmentDuration`, `AilmentDurationIncreased`, `AilmentDurationMore`, `EnemyDebuffDuration`), and magnitude terms (`AttackerChillMagnitude`, `TargetChillMagnitude`).

### Historical Freeze Differences and Open Questions

The numbers below are recorded worked-build investigations (not rerun on doc review). Boss poise `17×` vs. PoB2 `9.38×` alone makes PoB2 buildup ~1.81× higher on Pinnacle bosses:

| Build | `FreezeBuildupAvg` (PoBR / PoB2) | Known Cause |
| --- | --- | --- |
| benchmark Deadeye Ice Shot `b6ce7b3a4329` | `9.035 / 12.128` | Ratio `0.745 = 0.552 * 1.35` (poise × Rhoa enabling Minion Pact II 35% more; per-damage 35% inc, 25% more, Freezing Mark all match) |
| tuned Decompose `7505238a9c8d` | `0 / 1.079` | Poison cloud does not hit; Chaotic Freeze enables hits against targets taking supported DoT, not making the cloud itself hit |
| tuned Oil Barrage `02b94461578f` | `0.440 / 1.548` | Ratio `0.284` combines poise `0.552`, Cold mitigation `0.671` (Topotante 15% imported pen vs. 25%, Pounce's Mark 0% vs. 32%), and open `0.769` below |

In the 2026-10-17 Oil Barrage trace, [Tainted Strike](https://poe2db.tw/us/Tainted_Strike) (`22864`, `non_damaging_ailment_effect_+%_with_critical_strikes`, +30%) is counted by PoB2 into `EnemyFreezeBuildup` (combining with Suppressing Fire `44746` 40% more Immobilisation -> `1.30 * 1.40 = 1.82`), whereas PoBR queries Freeze buildup without crit-gated ailment magnitude (`1.40`). An opposite `-30%` mod shifted PoB2 by exactly `1.30×` (`1.5479 -> 1.1907`) while PoBR stayed `0.4401`. This isolates the diff without proving that "ailment magnitude" scales Freeze buildup in-game ([game keywords](https://poe2db.tw/us/Keywords) define magnitude and buildup separately); no engine change or known-difference waiver is added until verified.

### Inflicted Slow Magnitude

`base_debuff_slow_magnitude_+%` scales the slow portion of debuffs the player inflicts (distinct from incoming `base_slow_potency_+%`; `PassageUniqueAmanamuIncreasedDebuffSlowMagnitude` rolls 12–20; [Slow Magnitude Modifier](https://poe2db.tw/us/Slow_Magnitude_Modifier)). Currently wired into `EnemyChillMagnitude` additively with Chill magnitude (e.g. 30% base Chill + 20% Chill mag + 20% Slow mag -> 42%, capped at [50%](https://poe2db.tw/us/Chill), then scaled by target slow potency; applies to hit estimates and `ChillBase`/`ChillMinimum`, not final `ChillVal`/`ChillOverride`). Additive stacking with Chill magnitude is an assumption (**no in-game test**; [0.2.0 patch notes](https://www.pathofexile.com/forum/view-thread/3740562) confirmed additive stacking for Temporal Chains curse + slow magnitude, not Chill; `exporter: "absent"`). Enemy action-speed slows from Temporal Chains, Hinder, and Maim remain unmodelled.

## Stun, Pin, and Poise

`HeavyStunBuildupAvg` is average Heavy Stun buildup per landed hit as `%` of monster poise. Game `KeywordPopups` Stun/HeavyStun (`55`/`57`) base buildup on damage dealt (`Premitigation` `422` is distinct). PoBR reuses post-mitigation hit damage per type (evaluating Armour separately for non-crit and crit before blending, including crit-only damage), unmultiplied by hit chance, averaged per landed hit when alternating dual-wield.

Player Physical damage and Melee hits each grant 50% more buildup (multiplicative); Cold builds no Heavy Stun (`KeywordPopups[3]`). Monster 100% Physical / 33% Melee bonuses apply to monsters only.

[Daze](https://poe2db.tw/us/Daze) makes targets take 50% more stun buildup (`conditionEnemyDazed`, effective mode only). `daze_magnitude_+%` / `DazeMagnitude` scales this via `setup_env::scale_enemy_daze`: total multiplier `1 + 0.5 * (1 + i)` (multiplying the 1.5× base by `1 + i / 3`, so 50% increased -> 1.75× without altering Daze chance or duration; having a Daze source never auto-enables Dazed; `exporter: "absent"`, **no in-game test**).

Poise reads `GameConstants.HeavyStunDamageScale = 0.58`, level-matched `DefaultMonsterStats.PoiseThreshold`, player `EnemyHeavyStunBuildup`/`EnemyImmobilisationBuildup`, and enemy buildup/threshold modifiers. Unique rarity applies 500% MORE (`Mods.MonsterUnique2`, 6×) × `MonsterVarieties.PoiseThreshold / 100` under `Condition:Effective`. Active boss poise comes from `overlay/boss_poise_thresholds.json` (generated by `tools/pobr-pack`'s `ordinary_facts/boss_poise.rs`): Map Boss `313` (mode of `BossHealthBar` map rows) and Pinnacle/Uber `1700` (17×, Xesht row 1946; no separate Uber variety in exports). Vendor poise in `base/enemy_presets.json` is unused. `CannotStun`/`CannotHeavyStun` zero buildup; Mauling Stuns shares Focused Thrust's distance handling (`enemyDistance <= metres * 10`, default 0 if unset).

### Pin

`PinBuildupAvg` is post-mitigation average Pin buildup per landed hit. `KeywordPopups[60]` requires an explicit source allowing damage to build Pin:

| Source stat | Eligible damage |
| --- | --- |
| `base_physical_damage_can_pin`, `support_pin_physical_damage_can_pin` | Physical |
| `base_all_damage_can_pin` | All types |
| `local_all_damage_can_pin` | All hit types with that weapon hand |
| `all_projectile_damage_can_pin` | Projectile hits |
| `physical_spell_damage_can_pin_on_critical_hit` (Bone Chains) | Physical portion of spell crits only |

Maps to `CanPin` / `<Type>CanPin`; `cannot_pin` and "Cannot Immobilise" zero output (`calc::ailment::pin_terms` splits non-crit and crit). Uses `GameConstants[45].PinDamageScale = 4.2`, shares poise threshold (`PinThresholdModifier[48] = HeavyStunThresholdModifier[29] = 500`), and scales with `EnemyPinBuildup` / `EnemyImmobilisationBuildup`, target `PinBuildup` / `ImmobilisationBuildup`, and `active_skill_pins_as_though_dealt_damage_+%_final`. Heavy Stun's Physical/Melee 50% more bonuses do not apply to Pin (**no in-game test**). Pin support (`support_pin_buildup_pin_instead_of_stun`) zeroes Heavy Stun buildup and enables Pin without copying Heavy Stun skill modifiers as PoB2 does.

`PinBuildupRequired` is normally 100%, or `KeywordPopups[400].PrimedPin` (Normal/Magic/Rare/Unique `40%/50%/60%/70%`) with `pin_almost_pinned_enemies` (Constricting Command, `PinOnPrimed`, without granting buildup). `PinDuration` starts at `GameConstants[46].PinDuration = 3 s` scaled by `pin_duration_+%`, Pin support MORE, target `SelfPinDuration`, and debuff expiration rate (both 0 when unable to Pin). Threshold/duration rules are `exporter: "absent"`; Bone Chains is `differs` (PoB2 lets all damage types Pin using pre-mitigation average damage). Historical comparisons: Reap `3875ffe5d15e` `12.976 / 55.896`, Oil Barrage `02b94461578f` `6.615 / 17.082`, Crossbow Shot `406c76f8e89a` `6.747 / 12.506`, Impending Doom `add19135df93` `0.364 / 0` (oracle had empty `skillFlags`).

## 1.0 Enemy Debuffs and Legacy Compatibility

The following 1.0 rules (based on the [1.0 patch notes](https://poe2db.tw/us/Version_1.0.0)) activate via `poe_1_0_enemy_rules` whenever the loaded pack's `manifest.poe_version` is in the `1.0` series (never selected by build-code tree version). Base Poison/Bleed/Ignite durations and Bleed base DPS fraction read `GameConstants` first, falling back to the 1.0 values only if the table is absent:

- **Critical Weakness**: pre-1.0 (`0.5.5.10`) adds `+0.5%` base crit per stack (max 20); 1.0 adds `+1%` crit *after* increased/reduced and more/less (max 10), still bounded by crit cap and `NeverCrit` (e.g., 10% base, 200% inc, 2 stacks -> 33% legacy vs. 32% in 1.0 before accuracy/lucky; 8 s default duration is informational only).
- **Withered**: 1.0 gives `+5%` increased Damage over Time taken per stack (pre-1.0: `+5%` Chaos damage taken), max 10 stacks; Chaos hits no longer benefit and Chaos DoT does not double-count (self Wither is not simulated).
- **Blackflame, Persistent Wither, and Withering Disintegration** (`calc/withered.rs`): in 1.0, Blackflame (`wither_inflicted_also_does_fire` / `WITHERED_FIRE_HITS`) extends player-inflicted Wither stacks to enemy Fire hits, and `Withering Disintegration` (`WITHERED_CHAOS_HITS`) extends them to Chaos hits (neither double-counts Fire/Chaos DoT; minion-only Wither keeps standard DoT-only Wither). Cospri's Will and Blackflame persistent Wither are wired: explicit `multiplierWitheredStackCount` (including `0`) wins; when blank, a player with a Wither source and `WitheredStacksPersist` defaults to steady-state 10 stacks (else 0). Only `Withering Collapse` remains unwired.
- **Frostfire**: the three 1.0 stats (`consume_all_freeze_on_ignite`, `ignite_effect_+%_final_against_frozen_enemies`, `support_frostfire_ignite_effect_+%_final_per_freeze_consumption`) live directly in `rules::skill_stats` (suppressing the paired baseline line in `skill_env::stat_map` to avoid double multiplication). Active only in effective mode on a Frozen enemy with Frostfire support: configured `frostfireFreezesConsumed` (`n >= 1`, writing `FrostfireIgniteBonusUnits = n + 1`) grants `25% * (1 + n)` more Ignite magnitude (blank/0 = no bonus; target rarity indicates initial charges, not remaining charges or uptime).
- **Fully Broken Armour**: 1.0 raises non-player Physical hit damage taken from 20% to 25% (unchanged scaling/conditions; 15 s default duration does not imply uptime; separate Sundered Armour tearing is unmodelled).
- **Poison**: base duration extended from 2 s to 4 s (`GameConstants.BasePoisonDuration`, fallback 4 s; `PoisonDurationIsSkillDuration` still uses skill duration).
- **Bleed**: base DPS fraction raised from 15% to 30% (`GameConstants.BleedBaseFraction`, fallback 30%); base duration on monsters extended from 5 s to 8 s (player/minion Bleed keeps old rules; `SelfBleedDuration` remains `%`; Crimson Assault still overrides to 1 s in both versions).
- **Ignite**: base duration extended from 4 s to 5 s (`GameConstants.BaseIgniteDuration`, fallback 5 s).

Example (fixed 100 Physical non-crit hit): Poison stays 20 DPS/stack with total damage 40 -> 80; monster Bleed goes 15 -> 30 DPS with total 75 -> 240; at 2 guaranteed uncapped Poison hits/sec, concurrent stacks rise from 4 to 8.

## Blood Ground and Ground Area

Coagulation (`9290`) adds Bleed magnitude INC/reduced to Blood Ground Physical DoT (reading `AilmentMagnitude` INC only—never Bleed MORE, duration, or faster damage, and never causing Blood Ground to inflict Bleed). Eligible Physical DoT stages include Blade Plunge's blood ground, Vaal Banner's blood pool, Blood Nova's blood ground, Sand Disk's post-expiry pool, and Worldcutter's blood-empowered stage.

Its 20% more AoE applies only to explicitly selected ground stages (such as Oil Ground)—never to projectiles, explosions, or gas clouds merely because the skill has `CreatesGroundEffect`. Worldcutter's blood-empowered stage still includes a strike so its ground radius cannot be isolated and is not enlarged.

## Armour Break and On-Hit Effect Views

Player `AilmentThreshold` starts at half max Life plus flat additions and `%` of final max ES, scaled by threshold INC/MORE ([game keywords](https://poe2db.tw/us/Keywords)). Retains fractional precision (CI 1 Life -> `0.5`; PoB2 ceils to `1`; rounding boundary has **no in-game test**). Player `FreezeThreshold` lives in [Resistances, Mitigation, and Thresholds](defence.md#resistances-mitigation-and-thresholds)—do not confuse it with enemy `FreezeBuildupAvg`.

`LifeOnKill` / `ManaOnKill` / `EnergyShieldOnKill` sum flat recovery plus `%` of final max pool per player hit-kill (proxies excluded; respects no-recovery flags; never assumes kill rate or DoT kill credit). Cannibalism (`support_cannibalism_recover_%_maximum_life_on_kill`, II = 3) remains unmapped (the missing 81 on Amazon Twister `5355205a1743` is a mechanic gap, not a unit mismatch).

Fully Broken Armour removes enemy Armour and increases Physical hit damage taken on non-player targets (value above). `FullyBrokenArmourEffect` displays the scaled `%` and affects hits only when Fully Broken Armour is configured. The Molten One's Gift (`28542`) extends it to Fire and Storm's Rebuke (`22726`) to Cold and Lightning (`fully_broken_armour_and_sundered_armour_you_inflict_also_applies_to_*`), scaling the effect once (including the former's own 15% increased). Applied by the player to the shared enemy, minions also benefit (minion-only grants/effect do not alter it); requires Fully Broken Armour state even on 0-Armour enemies; DoTs are unaffected.

The following `calc::effect_views` fields are display estimates only and never auto-enable Fully Broken Armour, Dazed, Maimed, or Blinded (**no in-game test**):

- `ArmourBreakPerHit = (flat_break_BASE + heavy_stun_break + sum(post_mit_dmg * <Type>DamageAsArmourBreak / 100)) * (1 + INC / 100) * MORE * rarity_mult` (covering Physical, Fire, Chaos, all-hit, and spell/attack crit break sources). Shattering Blow (`53527`, `armour_break_%_of_armour_on_heavy_stunning`) adds 50% of pre-break enemy Armour when `conditionHitsAlwaysHeavyStun` is checked and the hit can Heavy Stun (merely marking the enemy Heavy Stunned does not trigger it; scaled by break mods and rarity multiplier; **no in-game test**). Local weapon flat break applies only to that hand; dual-wield weights both flat and damage-based break by landed hits per hand (with per-hand crit weighting; spell crit break uses crit share `c*m / (1 - c + c*m)`). Rarity multipliers: Normal `3×`, Magic `2×`, Rare/Unique `1×`. `ArmourBreakDuration` uses `GameConstants.BaseBrokenArmourDurationMs` (15 s in 1.0, 12 s legacy); `HitsToFullyBreakArmour = ceil(pre_break_armour / break_per_hit)`; `TimeToFullyBreakArmour = hits / landed_hits_per_sec`.
- `DazeChance` caps at 100%. `DazeUptime` / `MaimUptime` / `BlindUptime` / `CoveredInAshUptime` use base durations (Daze 8 s, Maim/Blind 4 s, etc.) with duration and expiration scaling assuming uniform hit arrivals (`n = rate * duration`, `k = floor(n)`, `f = n - k`, `uptime = f * (1 - (1 - p)^(k+1)) + (1 - f) * (1 - (1 - p)^k)`; `min(1, rate * duration)` at `p = 1`). `maim_on_hit_%` and `attacks_chance_to_blind_on_hit_%` apply to attacks only; immunities zero output.
- 1.0 Impale and enemy Corrupted Blood views: `MaximumImpales` (base 20), `ImpaleDamagePerStack` (30% of pre-mitigation impalable hit × Impale magnitude), `SpectralImpaleExplosionDamagePerStack` (60% base Chaos), `ElectrifiedImpaleExplosionDamagePerStack` (40% base Lightning), `ImpalesExtractedPerHit`, and Malice (`8478`) Ambush `CorruptedBloodPerHit` (30% of single hit before reserve cap); see [Levels, Crit, Hits, and Recovery](../calc-outputs.md#levels-crit-hits-and-recovery).
- `Maximum{Fire,Cold,Lightning}Infusions = 3 + specific/generic additions` (`BaseMaximumInfusionCount`). `SurroundedRadiusMetres` scales from 3 m with AoE; `BaseRequiredEnemiesToBeConsideredSurrounded = 5` never auto-places five enemies.
- `CurseActivationDelay` (on selected curses): `curse_delay_duration_ms * (1 + delay_inc - activation_speed_inc) * MORE` (Whispers of Doom `keystone_hex_master` = MORE 100, doubling delay).
- `RemnantsPerUse = 1 + chance_%_to_create_additional_remnant / 100` (`GeneratesRemnants` only; e.g. Remnant Attraction 10%, Lingering Illusion 156%). Created count != picked-up count and never multiplies Into the Breach Purple Flames; explicit pickup views live in [Quivers, Remnants, Volatility, and Combo](snapshots.md#quivers-remnants-volatility-and-combo) (`Storm's Recollection` scales `CreatedRemnantPotentialEffectGrantsPerUse` via `CreatedRemnantReappearCount`; `Elemental Equilibrium` post-pickup effect remains unmodelled).

These display-view rules are `exporter: "absent"`. Standalone `chaos_immunity` sets `ChaosImmune`, sharing `defence::chaos_immune` with CI for Chaos hits and DoTs (`exporter: "differs"`), while CI's pool conversion remains exclusive to CI.
