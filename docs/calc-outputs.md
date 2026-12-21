# Calculation Output and Breakdown Contracts

This document specifies fields returned by CLI `calculate-build`, WASM `calculate_build_json`, and the Calcs/sidebar views. For UI behavior see [Web Contracts](web-contracts.md); for game-rule formulas see [Mechanics Contracts](mechanics/README.md). Declare units and breakdown kinds for any new field in `display_catalog` first (PoB2 reconciliation keys are maintained offline in `tools/pobr-parity`).

`BASE` = flat/base value, `INC` = additive increased/reduced `%`, `MORE` = multiplicative more/less. Effective mode includes enemy mitigation and debuffs. Field IDs are stable API identifiers never altered by UI localization.

## CLI and WASM Responses

### Full Build Output and Diagnostics

Full CLI build and marginal-contribution outputs include data version, tree version, unsupported modifiers, and `provenance`. Consumers must preserve diagnostics and never represent unsupported modifiers as zero-effect. See [Data Snapshot Identity and Sessions](build-model.md#data-snapshot-identity-and-sessions).

| CLI Field / Flag | Meaning |
| --- | --- |
| `missing_items` | Used items the importer could not parse; outputs reflect the character without those items. |
| `reference` | Comparison against source `PlayerStat` (provided by offline `pobr-parity calculate-build`); main-skill minion `MinionStat` rows appear as `Minion*` (`pob_key = "Minion:<stat>"`), emitted only under exported conditions. |
| `output.minions` | Each spawned minion: monster ID, summoning source, `skill_id`, level, DPS, and defences. |
| `--breakdown <stats>` | Returns `breakdowns` and `main_skill` from `pobr_build::breakdown`; `Minion:<stat>` selects the main-skill minion including player-granted modifiers. |
| `--full-dps` | Returns `output.full_dps`, `full_dot_dps`, and `full_dps_skills` (also computed when requesting `FullDPS`/`FullDotDPS` breakdowns; omitted when unrequested so uncomputed zero never compares against references). |
| `output.ehp` | EHP inputs and intermediates: per-type `enemy_damage`, `taken_hit`, resource pools, hit counts, damage chances, and avoidance chances. |
| `--reference-basis` | Offline `pobr-parity calculate-build` only: runs output and breakdowns under reference basis and flags `reference_basis`. |
| `--usage` | Returns per-line usage ledger always under full game basis (never altered by `--reference-basis`; `beyond_pob2` attached by `pobr-parity` only). |
| `--lang <code>` (global) | Translates localized input modifier/item text to canonical English before parsing (`calculate --mod`, `parse-mod`, `explain-mod` + `--build` lines, `parse-item`), returning user-supplied lines verbatim in `unsupported` / `added_mod_texts` / `unsupported_modifiers` while rendering build-owned lines (`unsupported_modifiers`, `missing_items[].name`, breakdown `source_text`, usage `lines[].text`/`unparsed[].text`, `baseline_unsupported_modifiers`, `parse-item` `base`) in `<code>`. `unparsed` remainders, `source` tags, and explanatory prose remain English. Uses pack `i18n/<code>/` + `_meta.json` fallbacks without altering numbers, IDs, or math (`en-US` passes through; missing/corrupt pack or unknown locale errors; missing template chains warn and fall back to English). |

WASM `{ pob_code }` places failed items in `item_errors`. `line_usage_json` (JS `lineUsageJson`) accepts the same request as full calc and returns `{ usage, item_errors }` uncached (ledger statuses in [Where Inputs Can Be Lost](diagnostics.md#where-inputs-can-be-lost)). Enemy hit inputs for `TotalEHP` / `*MaxHit` are non-additive and exposed via `CalculationSession::enemy_hit_mods` rather than modifier rows; CLI omits WASM `derived` breakdowns.

### Minions and Breakdown Selection

WASM `calculateBuildJson` `minions[]` holds `index`, `minion_id`, `name`, `summoned_by`, `skill_id`, `level`, `dps`, `life`, `armour`, `evasion`, `energy_shield`, `stats`, `breakdowns`, and `breakdown_descriptors` (single-instance snapshot, never multiplied by count). `stats` includes Fire/Cold/Lightning/Chaos `*Resist`, `*ResistMax`, and `*ResistOverCap` (four final resistances carry step breakdowns; unmodelled fields are omitted rather than zero-filled).

`main_minion_index` (`pobr_build::main_skill_minion`) locates the active main skill's minion (absent if main group is disabled); `stats` also exposes `MainMinionDPS` (`Offence`, single-minion hit DPS, accepted by node power, variant comparisons, and attribution).

| Request Field | Behavior |
| --- | --- |
| Omitted `breakdowns` | Player `BREAKDOWN_STATS` plus all breakdowns for every minion. |
| `breakdowns: []` | Generates zero player or minion breakdowns. |
| `breakdowns: [id, ...]` | Deduplicates and generates only requested IDs (unknown ID = parameter error). |
| `breakdown_actor` | `{kind: "player"}` or `{kind: "minion", index}` (scoped to current response; out-of-range errors). |
| `include_descriptors: true` | Inlines player `breakdown_descriptors` (omitted by default). |
| `config_context: true` | Runs tracked session (`calculate_with_data_session_tracked`) to return applicable config context (omitted by default to avoid ~17.5% overhead during routine edits; requested on Config page). |
| `full_dps: true` | Computes Full DPS summary. |

Numeric results, actor identity, skill-overview caches, and Full DPS caches are unaffected by breakdown selection. `breakdownDescriptorsJson` and `displayCatalogJson` (`id`, `category`, `value_type`, `higher_is_better`, mirrored in `web/src/api/generated/display_catalog.json` with drift tests) require no game data and are fetched once per engine version.

| Breakdown Kind | Meaning |
| --- | --- |
| `steps` | Step-by-step trace (`BREAKDOWN_STATS`). |
| `sources` | One real `ModDb` query matching the calc stage's config and MORE precision. |
| `derived` | Formula reusing actual calc inputs without re-running mechanics (tests reconstruct the output from inputs). |
| `none` | No breakdown currently available. |

## EHP and Defence Fields

### Hit Damage and Resource Pools

All fields below read a single `EhpTerms` snapshot (`<Type>` in `Physical`, `Fire`, `Cold`, `Lightning`, `Chaos`):

| Field | Definition and Units |
| --- | --- |
| `<Type>EnemyDamage` | Enemy hit damage after enemy scaling and crit. |
| `<Type>TakenDamage` | Post-damage-shift, pre-mitigation damage. |
| `<Type>TakenHit` | Post-mitigation hit damage. |
| `<Type>TakenHitMult` | `TakenHit / TakenDamage` (0 when denominator is 0). |
| `<Type>EnergyShieldBypass` | ES bypass `%`. |
| Elemental `DamageReduction` | Fire/Cold/Lightning mitigation `%`. |
| `totalEnemyDamage` / `totalTakenDamage` / `totalTakenHit` | Assembled hit totals. |
| `ConfiguredDamageChance` / `ConfiguredNotHitChance` / `DamageTakenOnBlock` | Resolved hit probability / block-taken terms. |
| `<Type>EnemyDamageMult` / `EnemyPen` | Enemy damage multiplier / penetration pp (Physical & Chaos pen = 0). |
| `<Type>ResistTakenHitMulti` | Post-penetration resist multiplier (penetration never applies to negative resist). |
| `<Type>AttackTakenHitMult` / `SpellTakenHitMult` | Attack/spell damage-taken layers (averaged for `Average` category). |
| `<Type>AfterReductionTakenHitMulti` | Selected hit-category taken mult × deflection mult. |
| `<Type>BaseTakenHitMult` | Resist × mitigation × after-reduction mult (excluding flat taken). |
| `<Type>DamageReductionMax` & global `DamageReductionMax` | Mitigation cap `%`. |
| `<Type>ManaEffectiveLife` / `MoMHitPool` / `TotalHitPool` | Post-MoM life/hit pool and total hit resource pool. |
| `LifeHitPool` | Recoverable Life adjusted for deferred life loss. |
| Four `*ResistTotal` | Truncated uncapped resistance total (`resolve_resistance`). |

Under Chaos Inoculation (CI), Chaos taken is 0. `EnemyDamage`, `EnergyShieldBypass`, `EnemyDamageMult`, and `EnemyPen` carry kind `none`; attack/spell taken layers carry `sources`; derived formulas carry `derived`. Pools reflect real active layers (Life, MoM Mana, ES, Runic Ward, Aegis, Guard, ally/Companion sharing, `NearestShadeLife` forced to 0 without a Shade source). No reflect model exists (`TakenReflect` is omitted).

### Damage over Time Defence

| Field | Formula / Boundary |
| --- | --- |
| Four `*ResistOverTime` | `resolve_resistance` with `Dot` flag (`additional_*_resistance_against_damage_over_time_%` enters here only). |
| Five `*TakenDotMult` | `max((1 - ResistOverTime/100) * (1 - base_dr/100) * dot_taken_mult, 0)` (no Physical resist; CI Chaos = 0). |
| Five `*TotalPool` | Post-MoM Life + bypass-adjusted ES + non-bypassed Runic Ward (excludes hit-only deferred loss, Aegis, Guard). |
| Five `*DotEHP` | `TotalPool / TakenDotMult` (infinite when immune). |
| `EHPSurvivalTime` | `TotalNumberOfHits * enemy_action_time / enemy_action_speed`. |

Armour never mitigates DoT (only non-hit-specific additional mitigation up to caps applies). `net_recovery_terms` shares `recovery::dot_taken` so self-DoT net regen uses DoT resistances. Enemy action speed reads enemy `ModDb` (including Chill); attack time reads explicit `enemySpeed` (ms, `0` when unset—PoB2's 700 ms placeholder is not adopted). Historical pre-1.0 sample diffs (Shield Wall `fb03d7dce08e` Tacati wording -> [Resource Pools, Runic Ward, and Conversions](mechanics/defence.md#resource-pools-runic-ward-and-conversions); Infernalist Comet `d7afa87a05ea` rune wording -> [Known Deliberate Differences](pob2-differences.md#known-deliberate-differences)) reflect intentional text rules.

## Calcs Fields and Damage Views

### Levels, Crit, Hits, and Recovery

| Field | Definition and Limits |
| --- | --- |
| `GemLevel` | Effective running level = `GemBaseLevel + GemBonusLevels` ([Gem Levels, Quality, and Granted Skills](mechanics/items.md#gem-levels-quality-and-granted-skills)). |
| `PreEffectiveCritMultiplier` | `1 + max(0, crit_dmg_bonus)` prior to bifurcation/enemy crit reduction (`1` if `NeverCrit` or no extra crit damage; split Primary/Secondary). |
| `AccuracyHitChance` | Pre-block accuracy hit `%` (`100` for non-attacks or `CannotBeEvaded`/`global_always_hit`). |
| `AverageBurstHits` | Repeat hits per use (`BurstTerms::hits`, same source as `AverageBurstDamage`). |
| `ShadeLife` | Shown on shade-creating stages with `skill_shade_base_maximum_life`; also caps `NearestShadeLife` (0 if build has no Shade source, including passive grants). |
| `ShadeLimit`, `ShadeDuration` | Shared Shade cap (base 3) and lifetime (base 6 s); see [Static Limits and Shade Duration](mechanics/offence.md#static-limits-and-shade-duration). |
| `TrapLimit` | Character-wide trap cap (base 5 + `+N to Trap Limit`). |
| `OrbLimit`, `AdditionalOrbLimit` | Concurrent orbs for Orb skills with base limit (or delta when base is absent). |
| `DifferentCompanionAllowance` | Max distinct companion types (e.g. Trusted Kinship = 2, max across duplicates). |
| `SunderArmourChance` | Per-hit Sunder Armour chance against Fully Broken Armour targets (hit-weighted dual-wield; never alters hit mitigation or infers uptime). |
| `CorruptedBloodPerHit` | Malice (`8478`) Ambush Corrupted Blood = 30% of hit damage (post-mitigation in effective mode, pre-reserve-cap). |
| `MaximumImpales` | Max Impale stacks on target (base 20; clamps configured stacks; extracted-past-8s is separate). |
| `ImpaleDamagePerStack`, `SpectralImpaleExplosionDamagePerStack` | Pre-mitigation stored Impale damage (`30% * impale_magnitude`) and Spectral Chaos explosion (`60%` of stored; hand-weighted dual-wield). |
| `ElectrifiedImpaleExplosionDamagePerStack` | Electrified Lightning explosion (`40%` of stored per matching weapon; never adds to triggering hit or infers cadence). |
| `ImpalesExtractedPerHit` | Expected Impale stacks extracted on this hit (0 on impaling hits or unconfigured stacks). |
| Toxic Growth / Poisonburst explosion | `display_fake_attack_hit_poison` supplies Poison source damage only—zero direct hit damage, hit leech, Bleed, or Ignite (arrow itself still hits). |
| `LifeRecoverable` | When Low Life is explicitly checked, `max(1, min(unreserved_life, max_life * low_life_threshold))` without changing reservation ("count as Low Life" mods do not cap pool). |
| `EffectiveSpellBlockChance` | Under 1.0 (`poe_1_0_enemy_rules`), blockable hits share base block chance while independent spell-block sources/caps/lucky still apply separately; pre-1.0 keeps separate pools. |
| `GrenadesPerSecondFromCooldown` | Under 1.0 [Crossbow Grenades](mechanics/offence.md#crossbow-grenades), `1 / effective_cooldown` (natural supply rate, not actual burst/hit rate); breakdown also shows per-grenade cost and full-charge burst supply. |
| `DoubleProjectileChance` | Double-projectile chance for selected Dagger attacks (max 100%). |
| `ExtraSpellRepeatChance`, `CascadableSpellEchoChance` | Eligible spell repeat/echo chances (excluding triggered/instant/channeled/`CannotRepeat`), entering `SpellRepeatEchoDpsFactor = 1 + (repeat + echo) / 100`. |
| `TerrainChainChance`, `DetonationTime`, `MeleeStrikeRange` | Terrain chain `%` (0–100%, gated by no-chain), scaled detonation seconds, and melee strike range view. |
| `CoveredInAshUptime` | Estimated Covered in Ash uptime `%` (sibling of `DazeUptime`/`MaimUptime`/`BlindUptime`). |
| `AftershockChance`, `AftershockHits` | Slam aftershock surpassing chance (may exceed 100%) and expected primary-target aftershock hits per slam (including cascade & overlap). |
| `AftershockAreaMod`, `AftershockRadiusMetres` | First-aftershock AoE multiplier and radius (m), independent of initial slam AoE. |
| `AdditionalFissureChance`, `AdditionalFissureBranchChance` | Surpassing chances for extra fissures and branches (independent, may exceed 100%). |
| `MaximumNightguard`, `NightguardReservationDuration` | Embrace the Night cap and 5 s window (static display unless `availableNightguard` is configured). |
| `BaseEnergyShieldRecoveryPerBlock` | Base ES recovered over 4 s per block from final Armour (excluded from instant block recovery and regen). |
| `ManaCostSelfDamage` | Pre-mitigation Physical damage taken from paying initial Mana cost (excludes sustained channel drain). |
| `CullMultiplier` | `100 / (100 - culling_threshold)` (1 if no Culling or no trigger event; matches `CullingDPS`). |
| `ReservationDpsMultiplier` | `100 / (100 - enemy_life_reservation_%)` (1 if absent; matches `ReservationDPS`). |
| `EnemyAilmentThreshold` | Level-matched `monster_scaling.json` threshold × enemy INC/MORE. |
| `EnemyCritChance` | `base * (1 + inc) * (1 - crit_avoidance)` clamped 0–100 (`Always`/`Never` = 100/0; separate from `EnemyCritEffect`). |
| `MaxLifeLeechRate` / `MaxManaLeechRate` / `MaxEnergyShieldLeechRate` | Max leech rate/sec (compatibility default 20% / 20% / 10% of max pool × max-rate mods; see [Recovery, Leech, Recoup, and ES Recharge](mechanics/defence.md#recovery-leech-recoup-and-es-recharge)). |
| `DeflectEffect` | Deflected damage prevented `%` = `clamp(40 + BASE DeflectEffect, 0, 100)` (`base_damage_%_deflected`; **no in-game test**). |
| `SecondMinimalMaximumHitTaken` | Second-smallest of the five `<Type>MaxHit` values. |
| `SelfChillEffect` | Player `(100 + INC) * MORE` (sibling of `SelfFreezeEffect`/`SelfPoisonEffect`/`SelfBlindDuration` in [Self-Debuffs, Slows, and Player-Side Views](mechanics/defence.md#self-debuffs-slows-and-player-side-views)). |
| `EffectiveLootRarityMod` | `(1 + LootRarity_INC / 100) * MORE` (includes active charms; `LootQuantity` omitted). |

"Increased amount of Mana Leeched" modifies leech amount rather than max rate (see [Known Deliberate Differences](pob2-differences.md#known-deliberate-differences)). Single-instance leech drops legacy `LifeLeechInstanceRate` / `MaxLifeLeechInstance`.

### Flasks, Charms, and Breakdown Boundaries

Both flasks and active-cap charms emit per-slot `Flask<N>*` / `Charm<N>*` metrics even when unchecked (total recovery, instant, recovery/sec, duration, max charges, charges/use, uses on full, charge gen/sec, `*ChargesGained` multiplier; local `local_*` mods stay item-scoped; CLI `utility_stats` shares WASM logic). Single-use/charge metrics only—no trigger/uptime inferred (see [Flasks and Charms](mechanics/items.md#flasks-and-charms)).

Azmeri Brew copied cross-resource fields (`Flask<N>LifeRecovery`/`ManaRecovery` + `InstantRecovery`/`RecoveryPerSecond`) report only copied amounts without recursing. Reverie sets Life Flask `Uses = 0` while preserving per-flask stats. `Charm<N>LifeRecoveryOnUse`/`ManaRecoveryOnUse` include Arakaali's Gift; `Charm<N>FrenzyChargesOnUse` shows granted Frenzy Charges per use; `Flask<N>LifeRecoveryCanOverflow` / `EffectNotRemovedAtFullLife` / `BowAttackLifeFlaskChargesConsumed` / `BowAttackAddedPhysicalDamage` / `GuardOnUse` / `GuardOnUseDuration` expose their corresponding per-flask rules.

`NumberOfDamagingHits` / `NumberOfMitigatedHits` carry kind `none`; `MaxHit` reuses solved values without re-running solvers; `ChannelTimeToTrigger` reports Cast While Channelling time from 0 Energy to first trigger (`capacity / sustained_gain_rate`) without changing sustained DPS. Omitted legacy fields: `CausticGroundDPS`, `MirageCausticGroundDPS`, `SustainableTrauma`, `TrapCooldown` (`SkillDPS` lives in overview and Full DPS rows).

### Per-Use Effects and Conditional Views

| Output | Definition |
| --- | --- |
| `GuardOnBlockPercent`, `GuardOnBlockDuration` | Guard `%` of blocked hit damage (additive) and nominal seconds (non-additive); never assumes current Guard when blocked damage is unknown. |
| `DelayedEnemyHitDamagePercent`, `DelayedEnemyHitDamageDelay` | Delayed repeat damage `%` and delay seconds after taking a damaging enemy hit (excluded from EHP/MaxHit/recovery). |
| `DeflectedHit{LightStun,Bleeding,Maim}Immunity` | Protects deflected hits only (not global immunity). |
| `SpellCastEnergyShieldSacrifice`, `EnergyShieldSacrificeDoesNotInterruptRecharge` | Eldritch Empowerment ES sacrificed per spell cast (does not reduce persistent ES pool) and no-interrupt flag. |
| `BlockRecovery`, `CurseImmunity`, `ExposureImmunity`, `BlindImmunity` | Block recovery modifier (`(100 + INC) * MORE`, default 100%) and immunity views. |
| `EnemyStealthDetectionRangeModifier` | `%` stealth detection range modifier for enemies within 10 m. |
| `BannerRemovesDamagingAilments` | Active on Glory-spending Banner placement actions only. |
| `GloryPerSecondAfterLifeFlask` | Glory/sec on Glory skills when recent Life Flask use is explicitly toggled. |
| `FinalStrikesInSuccession` | Consecutive final strikes on `PerformsFinalStrike` skills without altering hit count or DoT. |
| `SelfBlindChanceOnHit`, `SelfIgniteChanceOnHit` | Self-inflict chance per hit respecting immunities and self Ignite avoidance (active self state stays config-driven). |
| `RageOnIgniteHit`, `RageOnLifeFlaskUse`, `RageOnSpellHit`, `EventRagePerSecond`, `InherentRageLossRate`, `InherentRageLossDelay`, `MaxRageOnHitChance`, `AllyRageRegen` | Single-event Rage gains (including `DruidicProwess` spell-hit Rage), configured event total, inherent loss rate (`BaseRageLossPerMinute = 300` = 5/s) & delay (`4 s`), max-Rage-on-hit chance, and Presence ally Rage regen ([Resource Generation and Current State](mechanics/snapshots.md#resource-generation-and-current-state)). |
| `GloryPerTwoSeconds` | Fixed 2-second Glory generation scaled by Glory generation multiplier on Glory skills. |
| `PowerChargeOnHitChance`, `PowerChargeOnCritChance`, `PowerChargeOnInfusionConsumption`, `{Power,Frenzy,Endurance}ChargesGeneratedPerSecond`, `Ally{Endurance,Frenzy,Power}ChargeOnHitChance` | Charge generation chances, infusion-consumption Power Charges (`infusionsConsumedPerSecond`), per-second totals, and ally-in-Presence on-hit charge chances. |
| `MaximumDarkness`, `DarknessRegen`, `FragileRegrowthPerSecond`, `Killstreak`, `ReapersTouch` | Max Darkness (`BaseMaximumDarkness = 30`, overridden to 100 by legacy Chayula), base Darkness regen/s, Dustbloom Fragile Regrowth/s (stacks via `multiplierFragileRegrowth`), and configured stacks. |
| `ElementalInfusionDuration`, `InfusionPreservationChance` | Collected infusion duration (`BaseInfusionDurationMs = 20000`, 20 s) and chance not to consume infusion (0–100%). |
| `NeurotoxinBuildupPerSpectralImpale` | Per-Spectral-Impale Chaos explosion Neurotoxin buildup (`GameConstants.NeurotoxinMultiplier = 80`, min 1%, cap 20% Unique / 100% else; **no in-game test** vs. 4× lower tooltip text; `conditionEnemyParalysedByNeurotoxin` sets `EnemyImmobilised` and +20% Chaos taken). |
| `RageOnLifeFlaskExpiry` | Rage gained when a Life Flask ends (checking final Strength threshold; never sets current Rage). |
| `ArmourGrantedToAllies` | Local item Armour × share ratio granted to Presence allies only. |
| `ReadyStanceSwordEchoChance` | Sword echo chance when main skill is used from Ready Stance (overview/Full DPS evaluate per effect; never multiplies damage). |
| `SprintHitHeavyStunBuildup` | Heavy Stun buildup `%` when hit while Sprinting (`conditionSprinting`: 100% default, 35% Unwavering Stance, 0 if stun-immune; +50% Sprint move speed enters `EffectiveMovementSpeedMod`, halved by Unwavering Stance). |
| `ArmourBreakDuration`, `ArmourBreakTaken`, `ArmourBreakMaimActive`, `EnemyLifeRegenerationBlocked`, `EnemyLifeRegeneration` | Break duration (1.0 base 15 s), incoming player Armour reduction (`incomingArmourBreak`), post-break Maim (4 s, -15% enemy Evasion) and blocked enemy regen, plus Abyssal Wasting (6 s or persistent, `-50% * mag`) and `EnemyLifeRegenRate` (Lasting Anguish). |
| `WitheredStacksEffective`, `WitheredStacksPersist`, `AbyssalWastingActive`, `AbyssalWastingPersists` | Explicit `multiplierWitheredStackCount` wins; blank defaults to 10 only when player has Wither source + persistence, else 0; Abyssal Wasting checks `timeSinceAbyssalWasting`. |
| `MeleeSplashTargets`, `MeleeSplashSecondaryDPS`, `IgniteSpreadDelay`, `IgniteSpreadTargets`, `IgniteSpreadTotalDamage`, `CurseSpreadTargets`, `CurseSpreadApplications` | Secondary targets from `nearbySecondaryEnemyCount`: melee splash DPS, weapon/global Ignite spread over `nearbyIgniteStayTime`, and Hex spread on `conditionCursedEnemyDied` (player Hexes only). |
| `CrushingBlowPrimedThreshold`, `CrushingBlowHeavyStuns` | Primed Heavy Stun threshold (`40%/50%/60%/70%` Normal/Magic/Rare/Unique); sets `AlwaysHeavyStunning` when pre-hit buildup reaches threshold. |
| `TotemCannotDie`, `BloodLossKillingBlowLifeLeech`, `BloodLossKillingBlowLifeLeechRate`, `AllySharedLifeLeechGainRate`, `CompanionReviveTime`, `MinionRevivalSpeedModifier`, `PurifyOnKillingBlowChance`, `PurifyExplosionBaseDamage`, `OfferingLife`, `OfferingCannotBeDamaged` | Recently-summoned totem invulnerability; killing-blow blood-loss leech; Corona of the Red Sun ally-shared leech; Companion revive time (15 s base) and reviving-minion revival speed `%` (identified by `is_resummoning_minion`, omitting unverified base seconds); Purify chance and 10% corpse max-Life Lightning explosion (`PurifiedCorpseExplodeLifePercent`); Offering spike max Life (`BoneOffering` 35%, `Pain/SoulOffering` 18% × `AllyLife`) and recent-offering invulnerability. |
| `Flask<N>CompanionLifeRecoveryOnLowLife`, `Flask<N>CompanionLifeFlaskChargesOnLowLife` | Emergency Aid per-event Companion Life recovery and flask charges consumed on Companion low-life trigger. |
| `UniqueTamedBeastLimit`, `HasShrineEffect`, `HitThornsChance`, `HitThornsAverageDamage`, `DecimatingStrikeActive` | The Natural Order unique beast cap; Guiding Palm shrine active flag (`GTShrine*Player` pulse DPS unmodelled due to missing tables); on-hit Thorns chance & pre-mitigation average damage; deterministic Decimating Strike flag on Full Life hits. |
| `EnduranceChargeConsumeLifeRecovery`, `PowerChargeConsumeManaRecovery`, `PeriodicRegenBurstLifeRecovery`, `PeriodicRegenBurstInterval`, `LifeLeechCanOverflow` | Kingsguard per-charge recovery; Igniferis periodic Life regen burst & interval; Couture of Crimson leech overcap flag. |
| `AvoidDeathFromHitsChance`, `CrossbowNotConsumeAmmoChance`, `WarcryExplodeCorpsePercent`, `CritKillExplodeLifePercent`, `IntimidateOnHitChance`, `IntimidateOnHitMagnitude`, `BlockCorruptedBloodDPS`, `BlockCorruptedBloodDuration` | Avoid death on hit (Barrow Dweller / Corruption Endures); post-reload no-ammo chance; Warcry corpse explode `%`; crit-kill Physical explode `%`; on-hit Intimidate chance & magnitude; Bloodbarrier on-block Corrupted Blood DPS & duration. |
| `OverkillNearbyDamage`, `DecayTransferredOnKill` | Nearby overkill splash (`OverkillDamageToNearbyPercent` × `KillingBlowOverkillDamage`) and transferred Decay (`DecayTransferOnKillPercent` × `KillingBlowEnemyDecay`). |
| `CompanionRevivalLifeRecovery`, `LowLifeTriggerLifeRecovery`, `ComboExpendedLifeRecovery`, `DeflectEvasionLifeRecovery` | Four single-event Life recoveries (companion revival, reaching low life, expending combo, deflecting based on Evasion—no event rates inferred). |

### Average Damage, Ranges, and Aliases

`TotalHitAvg` keeps player-side [pre-mitigation damage](https://poe2db.tw/us/Keywords) including crit average (distinct from PoB2 `AverageHit` which includes enemy mitigation and `AverageDamage` which also includes accuracy; excluded from reference-agreement totals).

`AverageBurstDamage` adds per-use repeats; `CombinedAvg` and `With{Ignite,Bleed,Poison}DPS` combine per skill; `IgniteDamage` etc. equal single-instance DPS × effective duration (never stacked DPS). `Duration`, `DurationSecondary`, `AuraDuration`, and `ReserveDuration` read four game duration channels (`null` = infinite for permanent curses). Internal AoE units `/ 10` = `AreaOfEffectRadiusMetres`. `PierceCount`/`ForkCount`/`ChainMax`/`SplitCount` share disable/conversion rules (infinite pierce = `100`). `FiringRate` is pre-reload rate; `ReloadTime` is pre-instant-reload time.

Aliases: `ShockEffect -> ShockEffectMod` (player × enemy `(1 + INC/100) * MORE`, default 1, 0 if unable to Shock), `AoeAreaMod -> AreaOfEffectMod` (multiplier, default 1), `TotalTotemPlacementTime -> TotemPlacementTime`. `BlockEffect` is `%` hit damage blocked (default 100; internal `block_effect` is taken share).

Calcs `<Type>{Min,Max}` and `TotalMin`/`TotalMax` are non-crit post-mitigation ranges (`component * EffMult`, fractional precision preserved—see [Known Deliberate Differences](pob2-differences.md#known-deliberate-differences); attacks populate `MainHand*`/`OffHand*` with top-level 0; spells populate top-level). `DpsMultiplier` folds skill, INC, MORE, grenade repeats, barrage, slam aftershocks (`AftershockDpsFactor`), and spell repeat/echo (`SpellRepeatEchoDpsFactor`), excluding `QuantityMultiplier`. `TotalNumberOfHits` is enemy hits survived before death (including avoided hits), not player hits. `StrikeTargets` never multiplies single-target DPS.

## Sidebar Mechanics, Limits, and Multiplier Views

Read from computed state in `calc/sidebar.rs` and `limit_display.rs` without running new mechanics:

### Movement, Auras, and Categorized Damage

| Field / Mechanic | Behavior |
| --- | --- |
| `MovementSpeedMod` / `ActionSpeedMod` / `EffectiveMovementSpeedMod` | Includes `ArmourTypes.IncreasedMovementSpeed` gear penalties, multiplied by Action Speed (rounded to `0.001`); negative Action Speed scales with `SlowEffectOnSelf` and strips under `UnaffectedBySlows`. |
| `MovementSpeedWhileUsingSkill` | For `UsableWhileMoving` / `can_perform_skill_while_moving` skills only, multiplies `movement_speed_+%_final_while_performing_action`. |
| `PresenceRadiusMetres` / `PresenceRadius` | Base 4 m (since [0.2.0](https://www.pathofexile.com/forum/view-thread/3740562)), reading Presence radius/AoE only (never skill AoE); internal units = `metres * 10`. |
| `AuraEffectMod` / `CurseEffectMod` | Display-only effective multiplier for selected Aura/Curse (already baked into buffs). |
| `ActiveMinionLimit` | `SelectedMinionLimit` for active summoning skill (1 for companions without a cap stat). |
| `ReservationDPS` | Strongest Blood Price enemy Presence reservation: `CombinedDPS * 100 / (100 - LifeReservationPercent)` in effective mode; reports extra slice only. |
| `BurningGroundDPS` | Ignited-ground stages (Ball Lightning, Incinerate, Oil Grenade, Spear of Solaris) read existing Ignite; direct burning ground reads skill DoT. |
| `DecayDPS` / `DecayInflictedPerSecond` | Legacy Profane Decay Chaos DoT (`DecayDPS`) vs. 1.0 non-damaging Decay application rate (`base_decay_to_inflict_per_minute / 60` × INC/MORE, independent of skill DPS). |
| `MirageDPS` / `MirageBurningGroundDPS` | Cloned-entity view (`skill_disabled_unless_cloned`, e.g. Mirage Archer; already included—never re-added to `CombinedDPS`). |
| `ExplodeChance` | `EnemyExplodeChance` capped at 100% (explosion damage not yet calculated). |
| `CombinedAvgToMonsterLife` | `CombinedAvg` as `%` of level-matched monster Life. |
| `CritBifurcates` | `1 + c / (2 - c)` (`c` = single crit roll including accuracy & Lucky; averaged across dual-wield; 0 if inactive/non-effective; UI renders `(val - 1) * 100%`). |

### Limits, Recovery, and Thresholds

| Field | Definition |
| --- | --- |
| `CharmLimit` | Active charm slots from `env_finalize::charm_slots`. |
| `EnemyCurseLimit` / `EnemyMarkLimit` | Player's own `player_curse_limit` / `player_mark_limit` (including `CurseLimitIsMaximumPowerCharges`; internal `enemy_curse_limit` is max across all casters). |
| `LightRadiusMod` / `{Life,Mana,EnergyShield}RecoveryRateMod` | `(1 + INC/100) * MORE` (recovery mods share `recoup_recovery_rate`). |
| `Global{Gem,Item,Weapon}AttributeRequirements` | Shared `global_requirement_modifiers` (including `GlobalAttributeRequirements`, default 1; The Vertex sets Item/Weapon multipliers to 0). |
| `LowLifePercentage` / `LowestAttribute` | `LowPoolThreshold * 100 = 35` and minimum of final Str/Dex/Int. |
| `FreezeThresholdAdded`, `FreezeThresholdMod`, `FreezeThreshold` | `(AilmentThreshold + FreezeThresholdAdded) * FreezeThresholdMod` (player defence display convention; **no in-game test**; distinct from `EnemyAilmentThreshold`). |

`MaximumChill`/`MaximumShock` (`ailment_apply::maximum_terms`, base 50 / 100) and `CurrentChill`/`CurrentShock` (`Env::applied_ailments`, `floor(min(max(source, enemy_existing), max))`, defaulting Shock to 20% only when explicitly Shocked in effective mode; PoBR never fabricates PoB2's 30% default Chill). Uncapped active `PoisonStacksMax` / `max_stacks` encodes as finite `0` in JSON (rendered `∞` in Calcs; never pooled into Full DPS finite poison caps).

### Permanent Reservation, Full Resource Thresholds, and Strike Targets

`LifeCancellableReservation` / `ManaCancellableReservation` = `max(100 - sum(BASE Extra<Pool>Reserved), 0)` (default 100; permanent reservations like Beidat/Midnight Bargain are unaffected by reservation efficiency). `DurationMod` = `max((1 + INC/100) * MORE, 0)` over `Duration`/`PrimaryDuration` (excludes ailments/mines). `FullLifePercentage` / `FullManaPercentage` default to 100 (overridden e.g. Idle Hands `UniqueFullManaThreshold1 = 90`, `exporter: "absent"`, never auto-enabling `FullLife`/`FullMana`). `StrikeTargets` = `1 + sum(BASE AdditionalStrikeTarget)` for `MeleeSingleTarget` (Strike) only (0 otherwise; Ancestral Boost follows [Ancestral Boost](mechanics/snapshots.md#ancestral-boost), never multiplying single-target DPS).

## Spirit Reservation

`SpiritReserved` reports total requested reservation across enabled skills even above max Spirit (`SpiritUnreserved = Spirit - SpiritReserved` may be negative—PoBR never silently disables skills to fit capacity). `MultipleReservation` summons calculate per gem (`groupCount` else gem `count`), rounding single-minion cost before multiplying by non-free count. PoB2 caps displayed `SpiritReserved` at max Spirit while leaving unreserved and breakdowns uncapped (`devtools/output_coverage.py` logs `oracle_before_pool_cap`). Free-amulet grants and item-skill deduplication remain independent diffs ([Known Deliberate Differences](pob2-differences.md#known-deliberate-differences)).

## Full DPS

`calc_orchestrator::full_dps::calculate` (opt-in via `DataOrchestratorOptions::full_dps`) sums every enabled effect in `includeInFullDPS` groups without simulating rotations, using `groupCount` (else gem `count`; non-positive/non-finite skipped). Each effect uses its own weapon set, passives, supports, trigger env, and minion instance; support-granted skills require an enabled compatible host in the same group (deduplicated per group); auto-generated item trigger rows skip when an editable group already includes that skill.

Hit DPS multiplies by count and sums. Bleed, Ignite, and Poison share their respective stack caps (`allocate_stacks` prioritizes highest single-stack DPS); non-stacking same-skill DoTs take strongest-wins while `DotCanStack` multiplies by count; global DoT cap and strongest Culling Strike apply once. Each `FullDpsSkill` row reports count, per-instance hit DPS, allocated DoT, contribution (summing to `FullDPS`), unsupported modifiers, and errors. `includeInFullDPS`, `groupCount`, gem `count`, and `enableGlobal1/2` round-trip via WASM `include_in_full_dps`, `group_count`, and `count`.

## Intentionally Omitted Fields

PoBR omits legacy constants and ungrounded guesses:

| Field | Reason / Replacement |
| --- | --- |
| `ActiveTrapLimit` / `ActiveMineLimit` | Replaced by `TrapLimit` (1.0 game constant) and `ActiveHazardLimit` (`HazardRuneLimit`, e.g. Conductive Runes = 20). |
| `BloodCharges*` / `InspirationCharges*` | Legacy unused stats; PoE2 charges are Endurance/Frenzy/Power only. |
| `<Type>TakenReflect` | Hardcoded false in PoB2; no player reflect mitigation model exists. |
| `OffensiveWarcryEffect` / `MaxOffensiveWarcryEffect` / `AilmentWarcryEffect` / `RallyingHitEffect` | PoE1 ally-scaled warcries absent from PoE2. |
| `LifeLeechInstanceRate` / `MaxLifeLeechInstance` | Retired pre-0.5.0 per-instance leech cap. |

Totem defences read gem-level game tables rather than PoB2's hardcoded 40 Elemental / 20 Chaos constants; see [Minions, Totems, and Allies](mechanics/minions.md).
