# Mechanics: Offence, Skills, and Buffs

Hits and skill types, damage conversion, enemy resistances and exposure, conditions and buffs, use rates, energy triggers, ammo, and AoE. See [Mechanics Contracts](README.md) for the index and writing rules, and [pob2-differences.md](../pob2-differences.md) for PoB2 differences.

## Hits, Skill Types, and Non-Damaging Effects

Leave No Trace (`52001`) has two independent effects. Non-persistent Fire Area skills gain the `Detonator` skill type, qualifying for Detonator Area and similar modifiers. Only damage stages actually detonated by a `Detonator` gain 20% more damage: per 1.0 skill descriptions, gas-cloud explosions (such as Gas Arrow) and Rapid Assault's spearhead explosion qualify; arrows, the poison cloud itself, and timed explosions do not. When a stage can also be triggered by non-detonator means, current inputs cannot distinguish the trigger source, so the bonus is withheld; detonation frequency is not inferred.

Wildsurge Incantation (`49363`, `keystone_wildsurge_incantation`) merges its header and three bullet lines into a single modifier applying only to `Spell AND (Storm OR Plant)`: 50% more Damage, 50% less Cost, and 75% less Duration. It reuses multiline passive merging and the three existing channels; individual bullets never parse as global bonuses, and skills with both `Storm` and `Plant` receive it only once. No plant overgrowth, storm uptime, or extra hits are assumed.

The valueless skill stat `global_always_hit` ("Your Hits can't be Evaded", also the implicit stat on hand wraps) bypasses evasion checks (`CannotBeEvaded`) and removes accuracy scaling from crit chance. Mace Strike's `skill_double_hits_when_dual_wielding` hits once with each weapon while dual wielding: DPS counts two hits while per-hit damage and crit chance stay unchanged. When the selected stat set carries `base_deal_no_damage`, the effect deals zero damage (`DealNoDamage`), and weapon or added flat damage cannot turn buffs, placement actions, or container skills into hits: Conductive Runes placement, Rolling Slam, Spearfield, Tempest Bell's primary stat set, and Hollow Focus's Bells evaluate to 0, while damage lives on the sibling Explosion, Slam, Hazard, Shockwave, or Nova stat set.

Explosive Demise detonates an allied minion below a life threshold (`command_minion_target_ally_below_x_life`) and deals no damage when no minions exist (all above in `rules::skill_stats::skill_modifiers`). Raise Shield and Parry attack using shield damage (`replace_off_hand_unarmed_attack_stats_with_shield_type`, scaling per full 5 Armour or Evasion on the shield); main-hand weapons contribute neither damage nor attack time (`skill_env::weapon::weapon_contribution`).

Raise Shield's text ("Release immediately after Blocking when an enemy is close to perform a Shield Bash") requires blocking first; its 250 ms minimum channel and 35 ms release belong to holding the shield up rather than bash cadence, so it bypasses the channel cycle and uses its own 550 ms attack time, assuming a blockable hit arrives whenever ready. Parry has no channeling stage stat and uses its 750 ms level-row time (`base_parry_duration_ms` is the enemy debuff duration). Both have **no in-game test** and do not simulate enemy attack or block rates.

`chance_for_extra_damage_roll_with_lightning_damage_%` maps to `LightningLuckyHitsChance`, not added Lightning damage. It feeds the existing per-type lucky hit roll; generic lucky and lightning lucky combine only on Lightning damage without altering ailment damage roll rules.

In [Parry's passive text](https://poe2db.tw/us/Parry), hit AoE and stun buildup belong solely to Parry. Rules match by skill name: `Parry Hit Area of Effect` feeds `AreaOfEffect` and `Parry has ... Stun Buildup` feeds `EnemyHeavyStunBuildup`, scoped to Parry only (`parry_hit_area_of_effect_+%`, `parry_stun_buildup_+%`, both `exporter: "absent"`). Defences "while Parrying" and "next attack after a successful Parry" still lack a parry event model and remain `unmodelled` in the ledger. See `special_mods.json` and [passive_tree_coverage.rs](../../crates/pobr-build/tests/skills/passive_tree_coverage.rs).

## Inherent Weapon Base Damage

`BaseItemTypes` implicit modifier IDs read `local_weapon_implicit_hidden_*` from `Mods`. When splitting base damage, each type scales from raw min/max and floors independently; the Physical portion then adds local flat physical damage and applies local physical `%` increased and quality. Extra flat implicit damage enters that weapon's hand by type, and minions copying weapon damage inherit these ranges.

For example, Infernal Crossbow's raw 29–164 range with `CrossbowImplicitFireDamageAndIgniteDuration1` (35% Fire) yields 18–106 Physical and 10–57 Fire. Fanatic Bow's `BowImplicitBaseChaosDamage3` adds 28–64 Chaos directly while keeping raw Physical intact. Runeforged variants indistinguishable by base name alone do not guess damage types.

## 1.0 Skill Use Rates and Frozen Costs

International 1.0.0 added a millisecond column after `ReservationMultiplier` in `GrantedEffectsPerLevel`. Only after verifying game version, column position, type, and record width does `pobr-pack` map it to `additional_weapon_base_attack_time_ms`. On Sunder, the primary wave adds 700 ms while the shockwave explicitly ignores it. Explicit same-name values take precedence, excluded inherited values do not leak into child effects, and inconsistent per-level added attack times fail pack builds.

Earthshatter quality scales with existing spikes on hit, read from a non-negative integer config capped at the skill's current spike limit (default 0, never inferred from attack rate). The bonus applies to hits only; ailments use base source damage.

Inhibition supports separately inspect currently held elemental infusions and whether the skill can consume them. Single-element supports multiply the other two elements when holding the named infusion; the generic support activates once for any held infusion. Only compatible supports in the same socket group block consumption. If the selected stage requires consuming a forbidden infusion, PoBR falls back to the base stage with a reason. Arc's extra damage/chains and Flame Wall's added Lightning damage follow the same consumption rules.

Quench computes single-event extra Cold damage on triggered skills that can actually consume a Frenzy Charge. It never fabricates trigger events for independently selected Buried Blades and never infers chilled-ground uptime.

Recovery from Warcries, planting Banners, and nearby enemy deaths is reported per qualifying event (`floor(max_pool * ratio)`), respecting no-recovery restrictions. Valour gained per Glory spent counts complete groups of 10; Banner expiry Glory refund uses the support-adjusted Glory requirement. Glory generation and refund report theoretical floats (in-game rounding order has **no in-game test**). Reservation stages have no placement cost and produce neither placement recovery nor expiry refund.

Chances to Intimidate, Aggravate Bleeding, retain charges, or gain extra random charges are displayed per skill condition. Surpassing reset chances for the first three traps on breaking stealth add independently onto the base chance without stacking across positions (may exceed 100%). Extra Freeze/Electrocute consumption counts from hazards are reported independently. None of these infer active enemy debuffs, event rates, or permanent uptime.

Extra spell repeat chance (`ExtraSpellRepeatChance`) and cascadable spell echo chance (`CascadableSpellEchoChance`) add as `1 + (repeat + echo) / 100` into `DpsEndFactors.spell_repeat_echo` (`SpellRepeatEchoDpsFactor`) in `calc::scaled_damage`, multiplying `dps_multiplier` and `hit_rate_multiplier`; gating excludes triggered, instant, and channeled skills plus `CannotRepeat` (the 5% repeat cast-time penalty is omitted; **no in-game test**).

Bow base implicit `bow_rain_skills_number_of_arrows_+%` scales arrow counts for `Rain` bow attacks while preserving existing landing-spot math. Guaranteed arrow multiplication currently floors fractional results (**no in-game test** for fractional behavior).

Sharpened Storm displays the double-projectile chance for selected Dagger attacks. `CreatesFissure` attacks separately display surpassing chances for extra fissures and extra fissure branches; Weapon Mastery adds 100 percentage points to branching. Hit counts are not multiplied without landing geometry.

Sand Disk AoE modifiers apply only to stat sets tagged `is_sand_disk_stat_set`, with `sand_disk_final_area_of_effect_+%_final` multiplying separately. Empowered-attack extra Cold damage and Freeze buildup reuse existing empowerment state. Riptide's Freeze buildup bonus requires the target to have an active Parry debuff (`parryActive`), not merely having parried recently.

Trap-triggered damaging skills (`TriggeredByTrap`) without their own cooldown inherit base cooldown and base stored uses from the same gem's throwing action (`ThrowsTrap`) at current level (`granted_effect_levels`). Throw cooldown recovery and support cooldown multipliers apply once each. When the throw action stores multiple uses, neither cooldown rounds up to server ticks; extra uses still belong only to the throw action. Side effects (like Freezing Trap's shards) do not inherit throw cooldown.

Expert Planning adds one cooldown use to skills with `Cooldown` and without `Instant`. Engineering Enigma adds uses only to `ThrowsTrap` actions (not inherited by trap-triggered skills). Flat total cast-time additions on spells apply after cast speed.

Under 1.0 data, an alternating dual-wield cycle is one main-hand attack plus one off-hand attack (total duration = sum of both hand times). Simultaneous dual-wield skills compute each hand's attack rate and take the arithmetic mean. `additional_weapon_base_attack_time_ms` (Added Attack Time, including inherent skill base attack time) adds onto the base interval before global and per-hand speed modifiers, while local weapon attack speed scales only the weapon's own portion; movement attacks with a `MinimumAttackTime` floor cap use rate after Action Speed while slower attacks and longer cooldowns still limit rate. `total_attack_time_+_ms` adds last to each action's duration. Example: 1.0 s and 0.5 s base intervals, 50% increased off-hand speed, +0.25 s added attack time -> 0.8 and 2.0 APS; simultaneous average = 1.4 APS; +0.5 s total attack time -> 14/17 actions/sec.

Totem placement and the skill used by the totem compute per-use cost and use rate separately. Multiple totems on the same row share the skill cooldown; when multiple Full DPS rows share a cooldown skill, Full DPS warns about possible double counting. Missing inherent cost data on built-in skills is called out in breakdowns.

[Mortar Cannon](https://poe2db.tw/us/Version_1.0.0) placement cooldown reads the sole enabled supported Grenade in the same socket group: the grenade's cooldown resolves under its own skill/support/gear modifiers and transfers directly to cannon placement without re-applying cooldown recovery or server-tick rounding (and without inheriting stored grenade uses). Placement cost reads the cannon's level row; supported grenade cost reads its own level row and support multipliers without extra halving.

Banner placement duration breakdowns also show required Glory (including support multipliers), reading radius, base duration, and base Glory from the level row without interpolating patch-note endpoints. Reservation stages require no Glory, and required Glory never implies Glory generation rate or Banner uptime.

Only Glacial Cascade's final burst can consume configured Freeze on the enemy: under 1.0 rules it grants 250% more damage across all rarities (using data-pack values when unified). Freeze describes the current hit rather than sustained uptime. See [1.0 Enemy Debuffs and Legacy Compatibility](ailments.md#10-enemy-debuffs-and-legacy-compatibility).

Inevitable Critical Hits (`InevitableCriticalHits`, including attack-only `Inevitable Attack Critical Hits`) raised the per-reroll crit damage bonus penalty in 1.0 from 30% less to 50% less (0 at >=2 rerolls), keeping bifurcated crit scaling; pre-1.0 packs preserve the original four-term geometric series.

Crossbow ammo skills' per-second resource cost (`calc::perform::resource_cost_use_rate`) changed in 1.0 to bill per shot (using `reload.effective_rate` divided by `repeats`, no longer zeroing cost/sec when `ChanceToNotConsumeAmmo >= 100`); pre-1.0 packs keep once-per-reload billing.

## Damage Conversion, Gain-as-Extra, and Restrictions

The Taming's three ground-probability lines evaluate separately for Fire, Lightning, and Cold. Twister reads `twister_gain_%_elemental_damage_of_corresponding_type` multiplied by the corresponding ground chance; if that element is already granted via ground or gear, the full ratio applies without stacking probabilistic gains. This estimates pre-mitigation expected extra damage without simulating individual throws (single-hit thresholds and ailment expectations can differ).

Withering Disintegration's `You deal no Damage over Time` zeroes skill DoT and damaging-ailment DPS while still resolving hits and applying ailments. `chance_to_poison_on_hit_with_attacks_%` at 100 displays guaranteed poison on attack hit, still requiring eligible damage and respecting `CannotPoison`.

"Gain #% of Physical Damage as Chaos Damage" (`PhysicalDamageAsChaos`, without the word "extra") enters the same gain table (`calc/damage.rs::gain_names`) as "as extra Chaos Damage" without reducing source damage. Embitter (`all_damage_gained_as_cold_instead`) redirects every row in that gain table to Cold (`skill_stats::GAINS_ONLY_COLD`).

Blackflame Covenant (`42680`, `keystone_fire_spells_become_chaos_spells`) applies only to selected skills with both `Spell` and `Fire`: it converts Fire to Chaos, lets Chaos hits contribute to Ignite, and makes that Ignite deal Chaos damage. The final step changes only enemy resistance and damage-taken lookups without recomputing base damage, magnitude, duration, or chance, and without double-dipping damage increases. Penetration still never applies to DoT, and the keystone stays in attribution. Grounded in [game text](https://poe2db.tw/us/Blackflame_Covenant) and active passives.

Remaining-chains bonuses describe only the selected hit (`clamp(max_chains - chains_used, 0, max_chains)`), never multiplying DPS by hypothetical target counts. Twisted Empyrean adds Cold damage to that hand from final maximum Mana using the `PercentStat` convention (ceiling each endpoint before damage effectiveness). Fire-to-Cold `with Mace Skills` uses the standard conversion matrix (normalizing above 100%); the exporter recognizes only legacy `of ... skills`, so this rule is `exporter: "absent"`.

Brutality's elemental/chaos prohibition maps to `DealNo*` for both players and minions, zeroing forbidden types post-conversion while keeping Physical MORE and support scope. Ailments check final dealt types: forbidding Chaos blocks Poison even from Physical hits; regular Ignite checks Fire while Blackflame Covenant Ignite checks Chaos. Blocked ailments keep zero DPS/stacks while retaining restriction provenance.

"Chance to ignore Physical Damage Reduction" remains unsupported (no probabilistic mitigation model). Second Wind's extra uses are also unsupported; prior corpus builds selected Convalescence's incompatible reservation effect, and PoBR never silently switches to an active effect to make a support work.

## Enemy Resistances, Exposure, and Damage Taken

Stronger-exposure supports amplify only Exposure applied by the supported skill. Each source applies global and skill-specific multipliers before taking the strongest value per element. When the user explicitly marks an enemy as Exposed to an element, an enabled skill in the alternate weapon set can count as the prior source. Frost Bomb pulses use base Exposure without inferring prior pulse counts; carrying a skill in another weapon set never auto-casts it or creates Oil Ground.

In 1.0, Rakiata's Flow inverts enemy resistances for elemental hits only while the skill is empowered. Barrage empowers an attack only when it actually grants repeats; manual config empowerment applies only to the selected skill effect. Having both active inverts resistance only once.

Explicit `enemyFireResist` / `enemyColdResist` / `enemyLightningResist` / `enemyChaosResist` replace the enemy preset's base resistance (including explicit `0`); omitted elements keep preset values. These are base values rather than final overrides—curses, exposure, and other modifiers still apply. Rakiata's inversion applies to elemental hits only; DoT reads uninverted resistance.

Dimensional Weakspot (`2344`, `treat_enemy_resistances_as_negated_on_elemental_damage_hit_%_chance`) inverts resistance on 15% of elemental hits. Normal and inverted hits each apply penetration and resistance-ignore separately before probability blending (penetration floors prevent averaging resistance first): e.g., 50% resist, 8% pen, 15% invert -> `0.85 * 0.58 + 0.15 * 1.5 = 0.718`.

`cannot_penetrate_or_ignore_elemental_resistances` blocks elemental penetration and ignore while still allowing inversion (Chaos penetration is unaffected); the example above becomes `0.85 * 0.5 + 0.15 * 1.5 = 0.65`.

Doryani's Prototype (`enemies_in_presence_lightning_resist_equal_to_yours`, `UniqueNearbyEnemyLightningResistanceEqual1`) overrides nearby enemy Lightning resist (and curse/exposure reductions) with the player's final post-buff, post-charge, post-resource Lightning resist. Minions, DoT, and Sacred Flame read the same enemy value. `EnemyInPresence = false` disables it; explicit enemy overrides and enemy max resist still take precedence. Positive player resist (+80% vs. enemy +75% cap) is a conservative untested assumption (**no in-game test**); frozen `chronomancer-10` sits at -184%.

The Coming Calamity's enemy resistance overrides keep `EnemyInPresence` without nesting into `EnemyEnemyInPresence`. Legacy of Northpaw's 7% base weapon crit replaces locally modified weapon base crit before flat added crit and global increases per weapon; unarmed, shield, spell, and inherent-crit attacks keep their own bases.

Elemental Exposure resolves after player defences (`calc::setup_env::reduce_enemy_exposure`, called from `perform`): Refraction III's "Banner applies {0}% Elemental Exposure per 1000 Armour" (`support_tempered_valour_banner_applies_%_elemental_exposure_per_1000_armour`, when planted) counts full thousands of player Armour, competes with all other exposures for strongest-wins per element, and scales by enemy exposure effect.

Config "Is the enemy Exposed to Fire?" represents player-applied Exposure and requires a matching-element source (`CanApply<Element>Exposure`, `setup_env::with_exposure_sources`: skill/support, on-hit exposure mod, Banner, or active exposure). Since 1.0, unspecified Exposure defaults to 30% (20% in pre-1.0); strongest wins per element so config flags never stack onto skill Exposure ([1.0 official patch notes](https://pathofexile2.com/community/post/683)).

Direct skill Exposures read the skill's own values. Oil Ground combines `skill_base_oil_exposure_-_to_total_elemental_resistance` with applicable quality into one debuff; usable Oil Ground skills on the active weapon set assume the target stands in oil. "Exposed to the Inferno" and similar mods require at least one active Exposure on the enemy.

Crushed reduces target PDR by 15 (can go negative, increasing Physical damage taken; stat `base_additional_physical_damage_reduction_%`, driven by `Condition:Crushed` or `EnemyCrushed`; [PoE2DB Crushed](https://poe2db.tw/us/Crushed)). Styrn's Ferocity (`support_knights_ferocity_crush_on_hit_ms`) Crushes the enemy whenever it supports any hitting skill (`skill_env::skill_crushing_on_hit`), e.g. Raise Shield Crushes targets hit by Shield Wall, assuming recent use within 8 s.

Culling Strike (Reap's `kill_enemy_on_hit_if_under_10%_life`) kills enemies at rarity-based thresholds (`culling_strike_<rarity>_threshold`: Normal 35%, Magic 20%, Rare 10%, Unique 5%), scaled by "increased Culling Strike Threshold." `CombinedDPS` multiplies by `100 / (100 - threshold)` (`calc::skill_dot::cull_multiplier_with_crit`), leaving `TotalDPS` unchanged and reporting the extra slice as `CullingDPS`. Detonate Living's `spells_have_culling_strike` applies to spells only.

Enemy `<Element>Resistance` and `<Element>Resist` are aliases in mitigation and breakdowns, so Xoph's Presence reduction sums with Exposure while explicit resistance overrides still skip both; hits, DoT, minions, and Sacred Flame share the resolved result.

## Conditions, Buffs, and Auras

Readied-stance usage, recent readied-stance usage, and active Buried Blades count read independent inputs. The first checks only whether the selected skill has `ReadiedSkill` and is self-used; recent readied usage can affect other skills; Buried Blades generic and Lightning bonuses each activate at >=5 blades. Heavy Blade grants 3% AoE per recent kill to Sword attacks up to 30%, never inferred from kill rate or a single-kill toggle.

When Into the Breach links with compatible Selfless Remnants, Purple Flame gains transfer to allies and no longer grant the player that extra Chaos damage (unless another un-transferred same-name source exists).

Blighted Blade grants Wither application only when the selected Dagger attack satisfies Ambush conditions. Instilled Venom requires a hitting skill and >=1 Necrotic Poison stack on the target (`multiplierNecroticPoisonsOnEnemy`; regular Poison does not qualify). Both read configured Wither stacks rather than estimating stacks from hit chance and duration.

Mark Effect (`mark_effect_+%`) scales both enemy Marks and the extra-damage buffs granted to the player by Freezing/Voltaic Mark (assuming active buff, without estimating trigger/uptime). Self buffs use `CurseBuff`, do not stack by name, and truncate to integers (`30%` at `+12%` -> `33%`; at `+21%` -> `36%`). Party exports preserve the caster's Mark Effect. The pinned exporter reads this as an unconsumed `LocalEffect`, so the rule is `exporter: "absent"` (**no in-game test**).

`curses_never_expire` makes timed curses permanent. In effective mode, `multiplierCurseDurationExpiredOnEnemy` records elapsed `%` of a timed curse: at `100%` the curse expires and is removed; between `50%` and `<100%`, `while_curse_is_50%_expired_curse_effect_+%` scales curse effect. Party exports snapshot active curses and effect multipliers from caster inputs; recipients apply only their own enemy-debuff modifiers. Elapsed time is never estimated.

Conditional damage uses explicit state: `conditionEnemyFrozen` / `conditionEnemyPinned` enter via `config_resolve::bridge_enemy_conditions` (having a Freeze/Pin source never auto-enables enemy state). Enabled Heralds set `AffectedByHeraldofAsh` / `AffectedByHeraldofThunder` in `calc_orchestrator::inject`; Coming Calamity's 40% elemental bonus requires the matching Herald. Selected triggered effects are marked `Triggered` in `prepare::stage_resolve_main_skill`. Attack-only added damage like Asphyxia's Wrath applies only to attacks.

Daze duration and attack Maim chance are documented in [Armour Break and On-Hit Effect Views](ailments.md#armour-break-and-on-hit-effect-views); Primed Pin threshold and duration in [Stun, Pin, and Poise](ailments.md#stun-pin-and-poise). Sources: `damage_+%_vs_frozen_enemies`, `bleeding_magnitude_+%_against_pinned_enemies`, `triggered_spell_spell_damage_+%`, `hit_damage_stun_multiplier_+%`, `daze_duration_+%`, `maim_on_hit_%`, `pin_almost_pinned_enemies`, and passives Coming Calamity, Seeing Stars, Maiming Strike, Constricting Command (Daze duration and attack Maim are `exporter: "absent"`).

`FireDamage`, `LightningDamage`, and `AilmentMagnitude` are read only when the selected skill has matching source damage; non-damaging skills like Mana Remnants report unmet conditions in the ledger rather than becoming unconditional bonuses.

Built-in buffs (Arcane Surge, Onslaught, etc., from `rules/common/buff_definitions.json`, installed into `data/overlay-common/` by `data:prepare`) are combat buffs: config "Do you have Arcane Surge?" sets a `Combat`-gated condition (`rules::buff_expander::expand_misc_buffs`). Explicit "You have Unholy Might" sets `Condition:UnholyMight`, whereas hit-triggered lines ("30% chance to gain Onslaught for 4 seconds on Hit") remain config-driven. Multipliers emitted by a buff (e.g. Unholy Might's magnitude 100 for "Gain 30% of Damage as extra Chaos Damage") merge into the multiplier table on expansion.

Weapon "+N to Accuracy Rating" (`local_accuracy_rating`) applies only to attacks with that weapon (`ingest::item::apply_weapon_hand_conditions`); Shield Wall attacks with a shield so main-hand accuracy is excluded. Lines naming "this Weapon" parse with a pending `{Hand}Attack` condition resolved by slot. Weapon-type damage ("Damage with Maces") and weapon flags apply only to weapon attacks (`Attack` without `NonWeaponAttack`, `conditions::attacks_with_weapon`); Shield Wall, Raise Shield, and spells are excluded while holding conditions ("while wielding a Mace") still apply. Meta-triggered skills (e.g. Fire Spell on Hit) carry `no_cost` while the meta gem keeps its Spirit reservation.

`buff_time_passed_+%_only_buff_category` scales buff expiration rate: 10% slower divides selected Buff skill duration and nominal `ArchonDuration` by `0.9` after duration scaling (respecting the expiration-slow cap) without affecting non-Buff skills, enemy debuffs, or Archon recovery, and without inferring uptime. Marked `exporter: "differs"` because PoB2 treats it as increased duration.

Into the Breach's Purple Flames ("7% of damage as extra Chaos ... stacks up to 10 times", [Into the Breach](https://poe2wiki.net/wiki/Into_the_Breach)) multiply `breach_flame_chaos_addition_%` by configured `PurpleFlamesCount` (max 10), scaling each stack by Remnant effect (skill/support `remnant_effect_+%` plus character "increased effect of Remnants" for `GeneratesRemnants`). "Effect and Duration of Flames of Chayula on You is Doubled" and red/blue flame specifics remain unmodelled. Decompose's poison cloud ("Poisons enemies as though dealing Chaos damage equal to {0}% of Corpse's maximum Life") always poisons without hitting, so it never crits and has no crit damage bonus (`skill_stats::corpse_damage_without_hit`, tagging `NeverCrit` when the selected stat set has no base hit damage). Its detonation has base Fire hit damage and uses skill crit chance. PoB2 keeps `CritMultiplier` on the non-hitting cloud even at 0% crit, creating a known reference diff.

Duplicate normal buffs compare like modifiers across all enabled copies before deduplicating rather than keeping the first copy (frozen Gemling08 has 22% and 50% crit Cast on Critical—only 50% and its source survive; disabled groups/gems are excluded). Persistent buffs keep existing alternate-weapon-set behavior. Identical `ExtraAura` lists inside same-name buffs take strongest-wins per numeric sub-modifier after effect scaling instead of stacking duplicate Offerings, preserving winning parent provenance in minion breakdowns and ledgers while stripping defeated sub-modifiers and empty wrappers (other LIST types still append).

Mana Remnants' persistent regeneration buff is separate from remnant pickup, so `RemnantEffect` does not scale persistent regen (normal `BuffEffect` and support eligibility still apply). Clarity II borrowing another minion effect for `Persistent AND Buff` is unverified and not permitted solely to match PoB2. Melting Maelstrom reports only finite single-flask recovery without assuming permanent uptime; Time of Need and Ghost Dance repeat intervals are not activation cooldowns.

War Banner's `base_skill_buff_banner_attack_speed_+%_to_apply` grants Attack Speed via the planted Banner aura (requiring the `BannerPlanted` snapshot, using standard aura scaling for player and allies without inferring Glory, plant rate, or uptime). The pinned exporter drops the speed stat, so reference basis turns off only speed while preserving damage and accuracy.

## Use Rates, Ammo, and Area of Effect

Crossbow firing effects read `base_number_of_crossbow_bolts` and `active_skill_reload_speed_+%_final` from same-group ammo, summing quality and level reload values first (`skill_env::mods::crossbow_reload_modifiers`). Requiem's `crossbow_skill_has_no_ammo` disables ammo consumption and reload time while active. Magma Spray's `off_hand_weapon_*_fire_damage` and `off_hand_*_added_fire_damage_per_15_shield_armour/evasion` count full 15-point increments of shield local defences and apply skill damage multiplier once (`skill_env::weapon::shield_elemental_damage_modifiers`).

Chayula's Will (`archon_of_chayula_tornado_attack_interval_ms = 200`) attacks 5 times/sec per tornado. The Stars Answer / Walking Calamity meteors read `walking_calamity_spawn_meteor_every_ms = 300 / 150` unaffected by attack/cast speed (`rules::skill_stats::skill_modifiers`, `calc_orchestrator::skill::mods::skill_timing_modifiers`). Assumes all impacts hit without blending every-15th empowered shots, multi-target cadence bonuses, or overlapping tornadoes (**no in-game test**).

Snap's `snap_damage_+%_final_if_created_from_unique` adds hit damage treating the configured Unique target as blast origin. Flameblast (`crates/pobr-calc/src/calc/flameblast.rs`) adds `charged_blast_spell_damage_+%_final_per_stack = 75` per stage (`FlameblastStage`, default 1, max `flameblast_maximum_stages = 10`, set via `skillFlameblastStages`; PoB2 code's own stage input is not yet wired); cycle time is `max(cast_time * stages, 490 ms) + 600 ms`, still bounded by cooldown.

Burgeon supports (`SupportBurgeonPlayer` / `Two` / `Three`, `rules::spell_hits`, `calc::flameblast::configure_burgeon`) uniformly use `ChannelMilliseconds` and `BurgeonDamageCap` across all channeled skills: effective channel time for Flameblast, `channel_time` for fixed-cycle `ChannelCycle` skills (including dual-wield cycles), and explicit user-configured `multiplierChannelling` (`ChannellingTime`) for sustained channels. If unconfigured on a non-triggered skill, no channel time is invented—a missing-channel-time diagnostic is emitted and `multiplierChannelling` is exposed in `config_context`. Triggered skills receive no Burgeon bonus.

Spell Echo's `echoed_spell_area_of_effect_+%` enlarges only echoes: `repeatMode` Average weights by `echoes / total_casts`, Final / Final DPS uses full bonus, and None uses initial cast AoE (`calc::skill_mechanics::calc_aoe`). Example: level-20 Frost Bomb (24 + 7 base radius) with 40% increased echo AoE and Spell Cascade 20% less -> Average area `×0.96` (3.0 m), initial 2.7 m, echo 3.2 m.

`light_radius_+%` never enlarges AoE without an explicit transfer: `light_radius_additive_modifiers_apply_to_area_%_value` copies INC at the item's 25–50% ratio; accuracy and damage transfers use `light_radius_increases_apply_to_accuracy` and `light_radius_additive_modifiers_apply_to_damage`, preserving conditions and provenance (INC/reduced only). `LightRadiusMod` itself reads light radius modifiers so the ledger reflects usage even without transfers.

Focused Thrust (`9227`, `projectile_damage_+%_with_spears_while_there_no_enemies_surrounding_you`) grants 40% increased Spear projectile hit damage at `enemyDistance >= 30` (3 m), staying inactive when distance is missing and hinting `enemyDistance` (treats the configured enemy as the sole enemy; **no in-game test**; `exporter: "absent"`).

Selected Warcries compute action rate and breakdowns using `WarcrySpeed` (merging generic Skill Speed once; Cast Speed does not apply) alongside base time, Action Speed, cooldown recovery, and explicit cooldown bypass (e.g. frozen Warbringer05 without cooldown: 800 ms base, 868% increased -> 12.1/s).

`FlameWallAddedDamage` uses the strongest enabled Flame Wall projectile buff usable by the active weapon set: flat Fire always applies, while Lightning applies only when `FlameWallInfused` is selected. Source effective level resolves first, then feeds the benefiting projectile's own damage effectiveness and pipeline without leaking Flame Wall's own damage or supports. Both toggles represent an explicit pass-through/infusion snapshot rather than simulated uptime.

Despite its legacy `attack_damage` suffix, Ice Bite's `support_ice_bite_buff_grant_%_added_cold_attack_damage` grants global Cold damage to both attacks and spells. Compatible sources provide the named Ice Bite buff (strongest wins) only when `FrozenEnemyRecently` is checked, without inferring freeze provenance or 6 s uptime.

### Energy-Driven Meta Gems and Invocations (`calc::energy`)

Modeled in `crates/pobr-calc/src/calc/energy.rs` and `crates/pobr-gamedata/src/domains/trigger_configs.rs` across all 7 trigger families: **Cast on Critical**, **Cast on Elemental Ailment**, **Cast on Block**, **Cast on Minion Death**, **Cast on Dodge**, **Spellslinger**, and **Elemental Invocation** (sustained throughput for Barrier Invocation and Cast While Channelling is not yet modeled; the latter reports `ChannelTimeToTrigger` only).

- Capacity reads `MAXIMUM_ENERGY` (`EnergyTriggerMaximum`); automatic triggers derive max energy from the total cost of supported spells in the group, while Spellslinger and Elemental Invocation separate their 500-energy reservoir from per-cast spell cost. Half-energy refund reads `EnergyRefundHalfChance` and computes probability-weighted expected events.
- External event inputs live in `crates/pobr-gamedata/src/domains/config_options/energy_config_options.json` (5 inputs gated by stable meta `if_skill` IDs: `energyIncomingHitRate`, `energyInvocationUsesPerSecond`, `energyMinionDeathsPerSecond`, `energyMinionPower`, `energyDodgeRollsPerSecond`).
- **Zero-rate on missing source**: when the required event source is missing—or a prerequisite mechanic is disabled (e.g. `CannotDodgeRoll`)—PoBR **no longer falls back to the spell's own cast rate**, outputting **0 trigger rate and 0 DPS** (while preserving single-hit damage) with `at_own_rate: false`, `source: null`, and a stable `missing_source`. Explicit zero event rate also stops triggering. Only reference basis (`on_reference_basis()`) uses `reference.at_own_rate_of_use` to match legacy exported numbers. See [Energy Trigger Rate](../pob2-differences.md#energy-trigger-rate) for per-family assumptions and PoB2 differences.

Support-granted effects (`SkillGrantedBySupport`) never inherit their host's meta trigger conditions or rate; proxies and minions use their own calculators. Doedre's Undoing's two cursed ground patches spawn one Witchtoad per 250 ms each (8/s total). When a support's trigger rate is unknown, single-hit damage and one non-stacking DoT (e.g. support-granted Blood Ground) remain visible without inventing sustained hit DPS or culling.

### Triggered Skills Requiring External Events

`GrantedEffectStatSets` and grant lines define trigger prerequisites: Molten Shower requires hits with the granting weapon, Moonbeam consumes Power Charges on hit, Blood Nova requires Life Flask use, Curtain Call requires Mark activation, and Dart Traps require hazard detonation. Users supply per-skill qualifying trigger counts/sec in config, capped by cooldown and server ticks. Molten Shower expects post-local-chance trigger counts (never summing dual-wield chances); Moonbeam counts one beam per trigger. Without an event rate, `skill_env::triggers` keeps single-hit damage, shade life, and cooldown ceiling, reports the missing condition, and zeroes actual trigger rate and sustained DPS. [Blood Nova](https://poe2db.tw/us/Blood_Nova)'s nova stage converts `support_blood_nova_%_of_current_life_consumed` of full unreserved Life (ceiling per percent-stat rules, then skill damage multiplier) into base Physical attack damage without counting Blood Ground hits, Corrupted Blood, ground DoT, or post-spend Life changes.

Mountain's Wake (`UniqueMountainsWake1`) gains 1 Crushing Pressure every 250 ms while stationary and spends 1 every 200 ms while moving (max 5/s). Given moving fraction `m`, rate is estimated as `min(4 * (1 - m), 5 * m)` / sec, assuming short alternating intervals without wasting the 15-stack cap; an explicit triggers/sec input overrides it (including `0`). Interval rules are `exporter: "absent"`; reference comparison disables `require_trigger_events` and uses own rate. **No in-game test.**

### Crossbow Grenades

[1.0 patch notes](https://poe2db.tw/us/Version_1.0.0) and [Explosive Grenade](https://poe2db.tw/us/Explosive_Grenade) specify that crossbows spend 1 cooldown charge per grenade fired and fire extra grenades sequentially. Under 1.0 data rules, PoBR displays this breakdown when the player directly fires a cooldown `Grenade` skill with a crossbow (not totems, proxies, triggers, other skills, or bolts).

`base_number_of_projectiles` plus extra-projectile mods (e.g. `grenade_skill_number_of_additional_projectiles`) determine firing demand; `grenade_skill_%_chance_to_explode_twice` re-detonates the same grenade without spending extra cooldown. When firing demand is known, full stored charges supply up to `min(demand, stored_uses)` grenades in one action (excluding mid-burst recharge or refunds). Natural cooldown recovery supplies one grenade per effective cooldown regardless of max charges. Without reliable burst spacing or overlap counts, these details never fabricate action rate, hit count, cost/sec, or DPS; pre-1.0 math is unchanged.

### Dark Effigy

Vile Effusion (`DarkEffigyProjectilePlayer`) fires once per distinct Chaos DoT type `N` on the target, scaling single-totem hit DPS by `N` with no extra base projectile. Native targeting's `100` additional projectiles never implies 101 single-target hits, and generic extra projectiles or chain conversions do not rewrite `N` ([Dark Effigy](https://poe2db.tw/us/Dark_Effigy), [PoE2 Wiki](https://www.poe2wiki.net/wiki/Dark_Effigy)).

Contagion, Essence Drain, Soulrend, and Profane Ritual require positive Chaos DoT, valid source, and compatible supports (each type counted once; all Poison stacks count as one type). Under pre-1.0 packs, Decaying Hex's Chaos DoT counts as one type when its curse passes limits, strongest-wins, and Hexproof checks; 1.0 turned Profane Decay into a non-damaging debuff whose application feeds only `DecayInflictedPerSecond` ([1.0 patch notes](https://pathofexile2.com/community/post/683/comment/1494)).

DoT type flags read only sources usable by the active weapon set (Pounce's Predator's Mark has `triggerable_in_any_set` and persists after weapon swap). Under pre-1.0 packs, if a stronger curse in another weapon set wins slot selection, a weaker copy's Decaying Hex drops with it. Explicit `EnemyPoisoned` true/false takes precedence; when omitted, an enemy with another Chaos DoT plus positive Poison chance/DPS/duration from Dark Effigy adds Poison as a sustained snapshot (Dark Effigy cannot bootstrap Poison with zero initial DoTs). Panel mode shows one hypothetical projectile; standard DPS is one totem, while saved totem count sums only in Full DPS.

### Deceleration (Heavy Projectiles)

Deceleration I and II pull projectile speed and damage penalties/bonuses from `support_slower_projectiles_projectile_speed_+%_final` and `support_deceleration_projectile_damage_+%_final`. The damage multiplier applies only to projectile damage (including skill DoTs explicitly scaled by projectile damage): e.g., on 1.0 packs, Charged Staff's projectile stage gains 10% / 15% more damage while ordinary slashes and readied spins stay unchanged. See [skill_damage_dps.rs](../../crates/pobr-build/tests/skills/skill_damage_dps.rs).

### 1.0 Offence Mechanics and Secondary Damage Views

- **Melee Splash, Overkill, and Decay Transfer** (`calc/combat_effects.rs`): `nearbySecondaryEnemyCount` computes `MeleeSplashTargets` / `MeleeSplashSecondaryDPS`; `killingBlowOverkillDamage` / `killingBlowEnemyDecay` compute `OverkillNearbyDamage` and `DecayTransferredOnKill`.
- **Terrain Chain, Detonation Time, and Strike Range** (`calc/skill_mechanics.rs`): `TerrainChainChance` (0–100%, gated by `CannotChain` / `CannotTerrainChain`), `DetonationTime` (only on skills with base detonation time, scaled by INC/MORE), and `MeleeStrikeRange` surface in Calcs without multiplying single-target hits.
- **Unravelling** (`calc/env_finalize.rs`): Threads of Chaos (`Grants Unravelling`) grants the matching elemental-ailment flags when `conditionUnravelling` selects `ColdUnravel` / `FireUnravel` / `LightningUnravel`.
- **Hit-Triggered Thorns & Decimating Strike** (`calc/combat_effects.rs`): Prized Pain and similar on-hit thorns output `HitThornsChance` and expected pre-mitigation `HitThornsAverageDamage`; hits on full-life targets emit deterministic `DecimatingStrikeActive` (the 5%–30% random life removal range is absent from client tables and not hardcoded).

### Base Projectile Count

`base_number_of_projectiles` is the skill's inherent total, mapped directly to BASE `ProjectileCount`. Orchestration adds a fallback base of 1 only for projectile skills whose selected skill and stat set lack a non-zero `base_number_of_projectiles` (matching the main mapper's skip-zero rule, never inferred from the merged total). Gear, supports, and quality add on top; non-projectile skills hide projectile count. See [projectile_base.rs](../../crates/pobr-build/tests/skills/projectile_base.rs).

When a support's stat set is provably an independent active effect (`SkillGrantedBySupport` plus stable ID and shared primary/additional set relationship), its block is never injected into the host as support stats; raw stats, support, effect, and host stay visible in unsupported diagnostics and Compare while valid support bonuses and cost multipliers work normally (e.g. From the Grave's three ice shards never inflate Raise Zombie's projectile count).

### Projectile Fork, Pierce, and Chain History

`skillForkCount` / `skillPierceCount` become `ForkedCount` / `PiercedCount`, clamped to the skill's actual capacity by `skill_mechanics::snapshot_projectile_interactions_taken` (unset/0 = initial hit; values above capacity or without sources have no effect). [Fork](https://poe2db.tw/us/Fork) (30% less after forking) and [Pierce I](https://poe2db.tw/us/Pierce_I) (20% less after piercing) activate through these states rather than penalizing the first hit or adding hits.

Close-range pierce grants `PierceChance` at `enemyDistance <= 30` (3 m); effective mode defaults distance to 20 (2 m) when unset.

Sniper (`11526`) grants `50% * clamp(enemyDistance / 70, 0, 1)` increased crit damage bonus to arrow projectile hits (identified by `skill_can_fire_arrows`, excluding Ice Shot shards), linearly interpolated to 7 m (**no in-game test** of the interpolation curve; see [passive_tree_coverage.rs](../../crates/pobr-build/tests/skills/passive_tree_coverage.rs)).

Displayed capacity never implies hit count: `PierceCount` folds `PierceChance / 100` (displaying 100 for pierce-all); Fork/Chain/Split/Bounce respect disable flags and capacities without assuming multi-hits or turning "chance for an extra projectile on fork" (`unmodelled`) into a DPS multiplier.

### Slam Aftershocks and Cascade Aftershocks

Governed by [Aftershocks](https://www.poe2wiki.net/wiki/Aftershocks) and [Surpassing Chance](https://www.poe2wiki.net/wiki/Surpassing_chance) in `calc::aftershock`. `your_slam_aftershock_chance_%`, `your_mace_slam_aftershock_chance_%` (checking `Mace` per attack hand), `shapeshift_slam_skill_aftershock_chance_%` (`SkillType:Shapeshift`), and `slam_aftershock_chance_%` (supports/quality, including totems/proxies/triggers) sum into `AftershockChance`, yielding `AftershockChance / 100` expected aftershocks. `SelfUsedSlam` excludes `Triggered`, `UsedByProxy`, `UsedByTotem`, `SummonsTotem`, `Trapped`, `RemoteMined`, `Persistent`, `Minion`, and `SkillIsTriggered`; non-slam sub-stages (projectiles, spike explosions, shockwaves) are excluded via `skip_slam_aftershocks` in `prepare.rs`. `EarthquakeAftershockPlayer` does not recurse; `SuperchargedSlamPlayer` adds stage aftershocks and extra aftershocks rather than multiplying them.

`your_aftershock_area_of_effect_+%` (`Aftershocks` `50253`) and `aftershock_area_of_effect_+%_final_from_support_dual_cascade_aftershocks` (`Tectonic Slams` / `SupportSlamAftershocksPlayer`, `-30%`) merge with generic AoE into `AftershockAreaMod` and `AftershockRadiusMetres` (`calc::skill_mechanics::calc_aftershock_aoe`) without altering initial slam AoE (`SuperchargedSlamPlayer` reads `SuperchargedSlamAftershockPlayer` base radius 12). `active_skill_aftershock_damage_+%_final` (e.g. `VolcanicFissurePlayer` `-70%`) and `aftershock_damage_+%_final_from_support_dual_cascade_aftershocks` (`-35%`) scale only aftershock damage (`impact + hits * AftershockDamage`), while hit rate (ailment stacks and on-hit views) uses `impact + hits`.

Cascade aftershock sources include Titan's `Mountain Splitter` (`59540`, `num_cascade_aftershocks_every_third_slam = 3`, excluding `CreatesFissure`, averaged over 3 slams) and `Tectonic Slams` (`SupportSlamAftershocksPlayer`, `number_of_dual_cascade_aftershocks = 1`, `-35%` aftershock damage, `-30%` aftershock AoE, `-15%` attack speed, excluding `CreatesFissure`/proxies/triggers/persistent via `exclude_skill_types`). PoBR uses raw stat values (`3` and `1`) without inventing extra side-branch multipliers. Default assumes 100% primary-target overlap, adjustable via `multiplierAftershockOverlap` (0–100%, default 100%), `multiplierThirdSlamAftershockHits` (0–3, default 3), and `multiplierCascadeAftershockHits` (0–1, default 1); **no in-game test** for overlap or branch counts. Pinned PoB2 excludes aftershocks from DPS and omits these stats, so lines are `exporter: "absent"`, 5 skill stats sit in `ABSENT_SKILL_STATS`, and reference basis disables `slam_aftershocks`.

## Static Limits and Shade Duration

Passive `36776` (`your_shades_are_spectral`, [Spectral Shade](https://poe2db.tw/us/Spectral_Shade)) converts 100% of Shade Physical damage to Chaos on stat sets carrying `apply_modifiers_to_damage_with_shades` (not inherited by the creating player attack; `exporter: "absent"`, **no in-game test**).

1.0 `GameConstants.datc64` supplies `TrapBaseLimit = 5`, `BaseMaximumNumberOfShadesLimit = 3`, and `BaseShadeLifetimeMs = 6000`. `base_number_of_traps_allowed` and `base_number_of_shades_limit_+` increase character-wide shared limits; `shade_duration_+%` scales Shade lifetime. Shade limit and duration display on shade-creating skills while Shade life reads the selected stage's `skill_shade_base_maximum_life`.

`orb_skill_limit_+` increases concurrent orbs for selected Orb skills (Orb of Storms and Solar Orb each have base limit 1 in `GrantedEffectStatSets`; Orb skills without a base limit show only known delta). Both limits are independent of cooldown stored uses.

## Evaluated and Intentionally Unmodelled

Retaliation-on-being-hit Thorns (`ThornsPlayer`) is intentionally unmodelled (note: player on-hit thorns such as Prized Pain / Serle's Grit are handled above under `HitThornsChance` / `HitThornsAverageDamage`). Client data has thorns damage/crit/leech/conversion stats but no standalone Thorns skill; pinned PoB2 synthesizes `ThornsPlayer` inside `CalcSetup.lua`. Retaliation DPS requires an enemy hit-rate input that PoBR does not fabricate (`enemySpeed` is not a generic thorns/EHP multiplier). Thorns modifiers remain reported as `inactive` / `unmodelled` rather than marked globally no-effect; future support would start with per-retaliation damage and explicit hit-rate input.
