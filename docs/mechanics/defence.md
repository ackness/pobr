# Mechanics: Defence, Resources, and Recovery

Resource pools, resistances, mitigation, recovery, and player-side debuffs. See [Mechanics Contracts](README.md) for the index and [pob2-differences.md](../pob2-differences.md) for PoB2 differences. Sequential-hit EHP and static recovery panels each have distinct boundaries: never treat potential panel recovery as continuous combat uptime.

## Resource Pools, Runic Ward, and Conversions

Cadigan's Forge sums local body-armour Armour and Evasion, granting 1 Runic Ward per full 5 points, plus 2 Runic Ward per full 5 local Energy Shield on the body armour. Global Armour/Evasion increases do not enter this conversion; the resulting Runic Ward then scales with global Ward modifiers. Only effects tagged `skill_is_infilitrator_stolen_kalguuran_skill` receive cost efficiency and zero reservation; ordinary same-name gems use their own cost and reservation.

Embrace the Night grants a Nightguard cap of `100 + 10 * level` with a 5-second retention window. By default PoBR displays only the static cap and duration without treating capacity as free Life; only when the user explicitly enters `availableNightguard` (clamped to `MaximumNightguard`) does Nightguard absorb damage 1:1 ahead of Energy Shield and Life (**no in-game test** for Chaos 2× interaction vs. ES).

`MaximumDarkness` reads `GameConstants.BaseMaximumDarkness = 30` (legacy Chayula's `Base Maximum Darkness is 100` overrides base via `PlayerHasDarkness`) plus flat and `%` modifiers, while Darkness damage reservation (`darkness_reservation`) remains `unmodelled`. Under 1.0 rules, Sorcery Ward (`calc/pool_setup.rs`) caps at `5,000`.

### Runic Ward

Runic Ward absorbs damage once Life reaches 1 (confirmed by the [0.5.0 patch notes](https://www.pathofexile.com/forum/view-thread/3932540)). Grasping Wounds (node `56162`, `life_loss_prevented_%`) defers only the Life portion of loss and does not protect Ward.

`pool_damage::reduce_pools` deducts Ward before capping overkill on Life. Example: 1,000 Life, 500 Ward, 25% life-loss deferral taking 1,500 damage -> 1,332 brings Life to 1 (333 deferred) and the remaining 168 hits Ward, leaving 332 Ward. Earlier PoBR and pinned PoB2 dropped overkill first, which could deduct only 1 Ward at 1 Life (affecting frozen Blood Mage 01/02/04/05/07/08—agreement with old references did not prove correctness). Covered by arithmetic tests; **no in-game test**; deferred-loss timing keeps the existing model.

Item Ward computes as `(base + implicit/explicit local_ward) * local_ward_+% * quality`: e.g. The Brass Dome's local Ward belongs to the body armour, while alloy/weapon wording feeds character `base_maximum_ward` (`calc_orchestrator::item::defence::item_ward_modifiers`).

`base_maximum_life_%_to_gain_as_maximum_ward` gains extra Ward from pre-scaling base Life before applying Ward modifiers (matching existing resource gain-as conversions and PoB2; **no in-game test**). Life/Mana conversion and gain results round to nearest integer; item defences sum in deterministic slot-name order so load order never flips `.5` ties.

Historical tuned Shield Wall `fb03d7dce08e` keeps Tacati's imported `+11%` Chaos Resist (not table `+13%`), giving 64% total vs. PoB2's 66%, and 2,162 Ward including Brass Dome's local `+991` (`ChaosMaxHit = 8001`, `TotalEHP = 35908.717951478` vs. legacy code ref `2468 / 11096.445514375`).

### Widow's Reign

`reserve_life_instead_of_loss_from_damage_for_x_ms` converts life loss from damage into Life Reservation ([current item text](https://poe2db.tw/us/Widows_Reign): 3,000 ms release window; `overlay/uniques.json` also holds the legacy 5,000 ms variant). `pool_setup` reads `DamageInsteadReservesLife`, and `PoolState.life_reserved_by_damage` tracks damage-induced reservation after ES, MoM, and other absorbers.

Damage reservation is distinct from max Life, ordinary missing Life from costs, and skill/permanent reservation. Even when ordinary Life is already missing, incoming damage still consumes reservation capacity and clamps current Life to remaining capacity without double-subtracting Life. Reaching zero remaining capacity is lethal (including CI's single point of Life); Chaos immunity and ES bypass work normally.

`life_recovery_cap` / `recover_life` restore ordinary missing Life without releasing reservation or reviving; sequential EHP hits and fast-forward steps share this cap for on-block recovery. Damage still generates Recoup (which cannot lift reservation), and reservation efficiency affects only skill reservation.

Initial `LifeRecoverable` is configured unreserved Life; subsequent states subtract added damage reservation while keeping skills active and permanent reservations (e.g. Beidat) unavailable. Unlike PoB2—which treats all toggleable skill reservation as initial capacity and allows normal recovery inside the hit loop—PoBR never assumes the player turns off skills; model that by editing config directly.

Neither static calculation nor the hit loop infers a 3 s / 5 s damage-free window or releases reservation automatically. Callers may pass explicit `life_reserved_by_damage` and `life` (no dedicated UI control). DoTs still hit Life/MoM/ES/Ward without hit-only Guard or deferred loss, and recovery panels represent potential ordinary missing-Life healing rather than reservation removal. Release timing, rounding, and deferred-loss interaction have **no in-game test**; internal math keeps continuous precision and existing deferral order.

### Missing-Life Recovery Before Hit

`missing_life_%_gained_as_life_before_hit` triggers before each enemy hit based on current recoverable missing Life. At full Life, the first hit recovers nothing; it raises neither max Life, full-life max hit, nor passive regen. Life reserved by damage does not count as missing, and `CannotGainLife`, `CannotRecoverLifeOutsideLeech`, and ES-protected life locks remain enforced.

Example: 1,000 Life, 30% missing Life recovered before hit, 400 net damage per hit -> remaining Life after hits 1–3 is `600`, `320`, `124`, lethal on hit 4. 50% full block scales expected incoming hits; halving damage to 200 per hit would falsely imply infinite survival.

Sequential simulation uses fixed representative hit damage. Block, deflection, and per-type avoidance scale expected hits by expected taken ratio; only guaranteed block enters per-hit block recovery. Event ordering and deferred-loss timers are not simulated. Fast-forward skipping occurs only when ES or Mana drains by a constant delta with all other pools static. Past 4,096 simulated hits, if survival is sustainable even with all damage hitting Life directly, EHP returns infinite; otherwise remaining pools are estimated with standard hit math.

### Other Resource Conversion Boundaries

Effects adding directly to Total ES (such as Discipline) apply *after* target-resource INC/MORE when converted to Life or Mana; they do not re-enter the base pool or loop back into the conversion matrix, while preserving provenance.

Companion damage sharing never exceeds incoming damage or the companion's remaining Life. Exact-zero Life kills cleanly (preventing floating-point immortality loops) while preserving true positive remainders. Incoming crits use the incoming Hit context rather than the player's selected skill type.

## Resistances, Mitigation, and Thresholds

Smith of Kitava's `modifiers_to_fire_resistance_also_apply_to_cold_lightning_resistance_at_%_value` copies Fire-resistance modifiers to Cold and Lightning at the specified ratio; `modifiers_to_maximum_fire_resistance_apply_to_maximum_cold_and_lightning_resistance` copies maximum Fire-resistance modifiers at 100%. Campaign resistance penalties are not Fire-resistance modifiers, and All Elemental Resistance already applies to Cold/Lightning so it is not double-copied. Eligible modifiers sum and scale preserving fractions (e.g. `.5`), truncating toward zero only on final and maximum resistance before computing overcap (`calc::offence::resolve_resistance`).

"Body Armour grants" passives apply only with a Normal-rarity body armour: Kitavan Engraving (`body_armour_grants_x_maximum_life_+%`), Leather Bindings (`body_armour_grants_x_life_regeneration_rate_per_minute_%`), and Tribute to Utula, Support Straps, Tantalum Alloy, Flowing Metal, and Molten Symbol (Spirit, Strength, stun threshold, resistances, max Fire resist, Armour applying to elemental damage, and Physical hits taken as Fire).

Crystallised Immunities (`5332`) counts `SkillGems.GemColour` across enabled support gems. In 1.0, one color must strictly exceed every other color: Red -> Ignite, Green -> Shock, Blue -> Chill immune; White participates in the comparison with no immunity; empty or tied leaders grant nothing (e.g. 3R / 2G / 2B -> Red leads). Legacy single-line "a majority" wording still requires >50% of total. Grants 100% avoidance via `IgniteImmune` / `ShockImmune` / `ChillImmune`. White participation follows literal "any other" wording (**no in-game test**).

Strong Chin (`10998`, `stun_threshold_+_from_lowest_of_base_helmet_evasion_rating_and_armour`) reads `LowestOfArmourAndEvasionOnhelmet`: the lower of helmet Armour and Evasion after local flat, local `%`, and quality—before global character defence scaling—added as `StunThreshold` BASE. Known bases use current game base values; unknown bases fall back to imported display values; missing either defence yields 0; stun-threshold INC/MORE applies afterward.

Projectile Bulwark (`19236`, `defend_with_%_armour_against_ranged_attacks`) defends with 120% Armour when incoming `enemyDamageType = Projectile` (checking incoming hit type, never the player's skill; Melee, Spell, Spell Projectile, Unspecified, and Average do not qualify). Scales effective mitigation Armour across taken damage, EHP, Max Hit, and breakdowns without altering panel Armour or borrowed Evasion/ES. Multiple "defend with" mods take strongest `ArmourDefense` rather than multiplying (**no in-game test**; `exporter: "absent"`).

Blade Catcher (`17029`, `defend_with_%_armour_against_critical_strikes`) defends with 200% Armour against enemy critical strikes. EHP resolves non-crit and crit damage, Armour, and mitigation caps separately before probability blending. Max Hit uses Armour guaranteed across all possible hits, so this bonus applies only when enemy crit chance is 100%. Strongest-wins applies across multiple Armour defence percentages.

`chaos_damage_reduction_%_from_evasion_rating` feeds the specified fraction of Evasion into the Chaos hit mitigation formula while keeping Chaos resistance and Chaos DoT unchanged.

Skin of the Loyal's four uncapped-resistance flags feed uncapped final resistance as *increased* (not *more*) Armour, Evasion, ES, or Ailment Threshold, reading post-buff/post-charge snapshots prior to defence conversions to avoid cycles. `CompanionInPresence` defaults on only when a Companion skill is enabled (explicit true/false wins). Hinder from an active curse sets `EnemyHindered`; mark/curse-dependent enemy mods forward again after curse-slot selection without duplicating existing entries, so Marked for Sickness requires an actually active Mark.

### Player Freeze Threshold

Currently displayed via three fields (`calc::sidebar`, `calc::limit_display`):

- `FreezeThresholdAdded`: non-negative flat addition including `%` of final max ES (`freeze_threshold_+`, `gain_%_maximum_energy_shield_as_freeze_threshold_+`).
- `FreezeThresholdMod`: INC/MORE multiplier from `freeze_threshold_+%` etc. (neutral `1`).
- `FreezeThreshold = (AilmentThreshold + FreezeThresholdAdded) * FreezeThresholdMod`, preserving all three terms in derived breakdowns.

[Freeze Threshold / Icebreaker text](https://poe2db.tw/us/Freeze_Threshold) confirms the threshold and "50% of max ES as extra threshold", and the [0.2.0 patch notes](https://www.pathofexile.com/forum/view-thread/3740562) confirm base player ailment threshold is half max Life. Neither directly proves using final `AilmentThreshold` as base or the add-before-scale order—this is a display-model assumption (**no in-game test**), affecting only player defence display (never DPS, EHP, or enemy Freeze buildup). See [limits_reservation.rs](../../crates/pobr-build/tests/skills/limits_reservation.rs).

## Recovery, Leech, Recoup, and ES Recharge

### Regeneration and Net Recovery

`calc/recovery.rs` separates three layers: raw regeneration, post-restriction/direct `LifeRegenRecovery` (etc.), and post-self-degen `NetLifeRegen` / `NetManaRegen` / `NetEnergyShieldRegen` / `NetWardRegen` (summed as `TotalNetRegen`; Rage drain enters only `TotalBuildDegen`).

Ward and Rage regen read `base_ward_regeneration_per_minute` and `base_rage_regeneration_per_minute`. Inherent player Mana regen (`character_inherent_mana_regeneration_rate_per_minute_% = 240`, i.e. 4% max Mana/s) is what "No inherent Mana Regeneration" removes. Igniferis (`life_recovery_from_regeneration_is_not_applied`) blocks actual Life recovery while leaving raw regen readable by transfer mechanics.

Self-degen sums unmitigated resource loss, mitigated self typed DoTs, and main-skill cost/sec (percent drains resolve against their own pool; enemy DoTs are excluded). Berserk (`skill_base_life_loss_%_per_minute_per_rage_while_not_losing_rage_to_apply = 6`) drains 0.1% max Life/sec per Rage. PoBR outputs net recovery even when no self typed DoT exists (PoB2 may omit it).

`LifeRegenAppliesToManaRegen` and `ManaRegenAppliesToRageRegen` copy only source regen INC (never BASE, MORE, or recovery rate), preserving conditions and provenance. Eldritch Will (`maximum_life_mana_and_energy_shield_+%`) targets the actual pool stats `MaximumLife`, `MaximumMana`, and `EnergyShield` (`Life`/`Mana` INC aliases do not enter pool totals).

### Leech

The [0.5.0 patch notes](https://www.pathofexile.com/forum/view-thread/3932540) restrict each resource to only the single fastest active leech instance at a time and cap single-hit total leechable damage at `40,000` (scaling all types proportionally when exceeded so extra elemental damage cannot backfill Physical leech).

PoBR uses the [game keyword](https://poe2db.tw/us/Keywords) 1-second base duration and drops the old 10%-of-pool per-instance cap. `base_life_leech_amount_+%` / `base_mana_leech_amount_+%` scale total leeched amount; `base_life_leech_rate_+%` speeds recovery rate without increasing total. Maximum leech rate applies INC/MORE before clamping instances; default caps of 20%/s Life/Mana and 10%/s ES remain compatibility conventions (**not confirmed constants from that patch**).

Sustained recovery estimates uptime from main-skill average hit rate (fastest instance recovers first; slower instances fill gaps after expiry; random crit timelines are not simulated), adding on-hit gains and instant leech per hit.

`LifeLeechRate` reports single-instance rate for an average hit; `LifeLeechGainRate` reports sustained recovery/sec (instance rate, hit cadence, overlap, instant leech, on-hit gain); `LifeLeechGainPerHit` reports average total recovery per hit (sustained total + instant + on-hit). Mana and ES mirror this split (`calc/recovery.rs::fill_leech_gain`; see [recovery_outputs.rs](../../crates/pobr-build/tests/display/recovery_outputs.rs)).

Mystic Harvest (`life_leech_also_recovers_based_on_elemental_damage_types`) lets existing Life leech % apply to elemental damage without granting a base % or lifting attack/spell gates. Essentia (`convert_all_life_leech_to_energy_shield_leech`) keeps damage-type eligibility while routing base Life leech to ES under ES amount, rate, recovery, instant, and block rules per [Stat Conversion](https://poe2db.tw/us/Stat_Conversion) (Life gain on hit still heals Life). Oisin (`mana_leech_from_elemental_instead`) replaces Physical with Elemental Mana leech without granting a % or overriding independent Chaos leech; the 40,000 cap still evaluates the whole hit first.

### Recoup

Per the [PoE2 Recoup keyword](https://poe2db.tw/us/Recoup), Recoup recovers the specified `%` of hit damage over **8 seconds** (never PoE1's 4 seconds; `4SecondRecoup` or `4Second<Resource>Recoup` changes base to 4 s). `recoup_speed_+%` / `RecoupSpeed` applies to Life, Mana, and ES as:

`duration = base_duration / ((1 + RecoupSpeed_INC / 100) * MORE)`

Positive speed keeps total recovered constant over less time (non-positive multipliers fall back to base duration; `exporter: "absent"`). Each resource then applies its own `LifeRecoveryRate` / `ManaRecoveryRate` / `EnergyShieldRecoveryRate` separately from Recoup speed.

Generic Life Recoup applies to all damage types taken; `PhysicalLifeRecoup`, `FireLifeRecoup`, `ColdLifeRecoup`, and `LightningLifeRecoup` add only to their matching type ("Elemental Damage Recouped as Life" expands to the three elements, likewise `recoup_%_elemental_damage_as_energy_shield` -> `Fire/Cold/LightningEnergyShieldRecoup`). `LifeRecoupRate` / `EsRecoupRate` breakdowns share these per-type inputs. [Sacrosanctum](https://poe2db.tw/us/Sacrosanctum) (`life_recoup_also_applies_to_energy_shield`) currently copies only generic `LifeRecoup` (keeping ES duration/recovery rate) and does not yet copy type-specific Life Recoup.

"Physical Damage prevented Recouped as Life" (`physical_damage_prevented_recouped_as_life_%`, [Made to Last](https://poe2db.tw/us/Made_to_Last) 5%, Wandering Reliquary 50%) uses a dedicated prevented amount: Physical damage entering physical mitigation minus damage after Armour, additional PDR, caps, and Overwhelm (excluding damage shifted to other types, downstream damage-taken multipliers, block/partial block, deflection, and evasion). Informed by [Iron Ward](https://poe2db.tw/us/Iron_Ward), this is a modeling assumption (**no in-game test**; [2024 bug report](https://www.pathofexile.com/forum/view-thread/3661840) and [2025 thread](https://www.pathofexile.com/forum/view-thread/3882155) are unconfirmed leads). Accumulated in the EHP loop and summed by `survivability::life_recoup_terms` (`exporter: "absent"`).

Forsaken Bangle's Chaos prevented Recoup uses the same boundary with Chaos resistance/mitigation for Life and Mana (see [Flasks and Charms](items.md#flasks-and-charms), [survivability.rs](../../crates/pobr-calc/src/calc/survivability.rs), [recovery.rs](../../crates/pobr-build/tests/display/recovery.rs)).

### Energy Shield Recharge

`energy_shield_from_focus_+%` and `shield_armour_evasion_energy_shield_+%` add global increased defence scoped to matching off-hand local defence. The Focus rule is `exporter: "differs"` (game requires `UsingFocus`; exporter applies to any off-hand).

`energy_shield_recharge_rate_+%` / `virtual_energy_shield_recharge_rate_+%` feed `EnergyShieldRecharge`; `energy_shield_delay_-%_while_affected_by_archon` feeds `EnergyShieldRechargeFaster`. `MovementSpeedAppliesToEnergyShieldRecharge` copies only Movement Speed INC (preserving conditions/provenance; never base speed, MORE, Action Speed, or movement penalties, and never assuming recharge uptime).

Thawing Charm (`charm_energy_shield_recharge_starts_when_used`) follows the active-charm convention (`EnergyShieldRechargeBase = 0` under `UsingCharm`, without simulating charm trigger or uptime; `exporter: "absent"`). [Scarred Faith](https://poe2db.tw/us/Scarred_Faith) (`keystone_alternate_es_recovery`) zeroes recharge amount, rate, and delay while its separate no-regen clause zeroes net ES regen absent other flows. EHP sequential hit pools currently exclude ES recharge.

## Charges and Resource Events

`PowerChargesDuration` / `FrenzyChargesDuration` / `EnduranceChargesDuration` start from [Charges' 15 seconds](https://poe2db.tw/us/Charges), multiplied by generic and charge-specific `(1 + INC / 100) * MORE` (floor 0): `charge_duration_+%` covers all three, `base_charge_duration_+%` is generic, and `frenzy_charge_duration_+%_per_frenzy_charge` reads resolved Frenzy count. Fractions are preserved (`3% reduced` -> `14.55 s`; PoB2 floors to `14`; tick rounding has **no in-game test** and expiry/uptime is not simulated).

[Resonance](https://poe2db.tw/us/Resonance) (`keystone_charge_cycle`, `gain_*_charges_instead_of_*`) rotates Power -> Endurance -> Frenzy -> Power once. Without a charge-gain event model, configured charges above minimum are treated as gained charges; minimums and maximums do not rotate, and rotated counts merge up to target caps.

Conduit (`33979`, `keystone_conduit`) redirects gained charges to Presence allies using the same snapshot, leaving the player with minimum charges only (even alongside Resonance; **no in-game test** for minimum-charge retention; ally charge receipt is unmodelled; `exporter: "absent"`).

"Endurance Charges consumed recently" is separate from held counts (see [Configuration and Enemy Settings](snapshots.md#configuration-and-enemy-settings)), whereas legacy "consumed Power Charge recently" still approximates via removable Power Charges (see [Uniques, Jewels, and Passive Text](items.md#uniques-jewels-and-passive-text))—do not treat them as the same event model.

[Event Horizon](https://poe2db.tw/us/Event_Horizon) (`chaos33_`, `lose_%_of_life_and_energy_shield_when_you_use_a_chaos_skill`) drains 3% of final max Life and ES per self-used selected Chaos skill use (matching cost cadence, once per repeat sequence; excludes triggers/proxies), entering net recovery and `TotalBuildDegen` as unmitigated life/ES loss unaffected by cost modifiers (both this and Scarred Faith's no-regen line are `exporter: "absent"`).

Thaumaturgical Dynamism (`ascendancy_gemling_charge_generator_buff_display`) derives 1 event per 5 s (`0.2/s`) from `BuffTemplates.AscendancyGemlingChargeGenerator` (`gain_random_charge_every_X_ms_from_total_socketed_gem_attribute_requirements = 5000`; [buff data](https://poe2db.tw/us/Thaumaturgical_Dynamism)). `calc::charge_generation` displays total event rate only (Conduit redirects to allies; duplicates do not stack) without inventing per-charge probabilities, current counts, trigger chains, or fake PoB keys.

## Self-Debuffs, Slows, and Player-Side Views

Unlevelled Despair self-curses on gear use level-1 `DespairPlayer` from current data, scaled by `CurseEffectOnSelf` with symmetric rounding matching PoB2 (`-35` base Chaos resist at `75% reduced` -> `-9`), without consuming enemy curse slots.

[Stolen Sight](https://poe2db.tw/us/Stolen_Sight) requires a nearby Blinded enemy and grants +20% Accuracy, +20% Evasion, and +30% Crit Chance scaled by inflicted Blind magnitude. `BlindEffectReversed` (`calc/blind.rs`) flips Blind's accuracy/evasion penalty into a bonus; `Unsight` (`EnemiesNearMarkedAreBlinded`) blinds non-immune enemies in effective mode when `EnemyNearMarkedEnemy` is set. Deterioration checks whether the player currently has Bleeding, Ignite, or Poison and blocks applying new damaging ailments without removing existing ones.

1.0 defence and mobility additions: `DeflectedHit{LightStun,Bleeding,Maim}Immunity` protects deflected hits only (not general immunity); `IncomingDamageUnluckyChance` (The Spring Hare / Deceptive Coin) and `IncomingLightningDamageUnlucky` (The Black Cat) make incoming enemy hit rolls unlucky; `EnemyAccuracyDistancePenalty` (Stay Light, Use Cover / Vigilant View) decays enemy accuracy by configured distance; Sprinting (`conditionSprinting`) adds inherent `+50%` Movement Speed (halved by Unwavering Stance) and outputs `SprintHitHeavyStunBuildup`; `MovementSpeedExclusive` (Amanamu's Gaze / Queen of the Forest, `calc/sidebar.rs`) excludes all movement-speed modifiers except itself and Sprinting.

`SelfFreezeEffect` / `SelfPoisonEffect` and sibling self-magnitude views report non-negative `(100 + INC) * MORE` percentages. `non_damaging_ailment_effect_+%_on_self` covers Freeze, Chill, and Shock; `unaffected_by_damaging_ailments` zeroes Poison effect. Blind has no self-duration stat (`blind_duration_+%` is outgoing), so `SelfBlindDuration` is `100% * DebuffExpirationModifier / 100`. These views do not simulate incoming hits.

`calc::skill_use_time::action_speed_factor` handles negative `ActionSpeed` uniformly across skills, warcries, proxy placement, channeling, and movement. Per [PoE2 Slow](https://poe2db.tw/us/Keywords), distinct slows multiply, each scaled first by `SlowEffectOnSelf` (`base_slow_potency_+%`, e.g. 50% slow at 30% reduced potency -> 35% slow). `UnaffectedBySlows` (`slows_have_no_potency_on_you`, Wanderlust / Relentless Pursuit) removes slows while keeping positive speed (`exporter: "absent"`). All current negative `ActionSpeed` sources are debuffs (self Chill, Temporal Chains, Maddening Presence); non-debuff action-speed reductions (`action_speed_-%`, `overencumbered_action_speed_+%_final`) must use separate names when added so they never scale with slow potency.

`calc::player_debuffs` scales explicitly configured self Shock and Chill by `SelfShockEffect` / `SelfChillEffect` (`shocked_effect_on_self_+%`, `chill_effectiveness_on_self_+%`, e.g. Stormwalker 40% reduced: 15% Shock -> 9% (`absent`); Chill requires both Chilled state and explicit `conditionChilledEffect` / `ChillVal`, e.g. 50% -> 30%, then scaled by slow potency). Neither guesses incoming damage nor flips reduced effect into a buff.

`CurseEffectOnSelf`, the six `Self<Ailment>Duration` views, `CorruptedBloodImmunity`, `BlindImmunity`, `MaimImmunity`, and `HinderImmunity` are player-side modifier views. Durations sum specific, all-ailment, and elemental-ailment modifiers (including Cool Headed / Warm Blooded / Strong Hearted 50% less) multiplied by `DebuffExpirationModifier = 10000 / (100 + expiration_rate)` (`debuff_time_passed_+%`). `ExposureEffectOnSelf`, `WitherEffectOnSelf`, `SelfBleedEffect`, and `SelfIgniteEffect` read `exposure_effect_on_you_+%`, `withered_effect_on_self_+%`, `base_bleeding_magnitude_+%_on_self`, and `ignite_effect_on_self_+%`.

1.0 adds two explicitly configured incoming player debuffs: (1) **Incoming Corrupted Blood** (`calc/ehp/corrupted_blood.rs`) under `poe_1_0_enemy_rules` when `selfCorruptedBloodStored`, `incomingCorruptedBloodApplied`, or `selfCorruptedBloodExcessRecovery` is set, capping stored pool at 50% max Life (0 if `CorruptedBloodImmune`) without double-counting cost life loss as damage taken; (2) **Incoming Armour Break** (`calc/armour_break.rs`) subtracting `incomingArmourBreak` scaled by `ArmourBreakTaken` from final player Armour. Other incoming curses, ailments, Maim, and Hinder remain unsimulated; generic `PhysicalDegen` lacks ailment identity/duration and is unaffected by Bleed duration/immunity mods.
