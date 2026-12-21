# Mechanics: Minions, Totems, and Allies

Minion creation, skills, and counts; auras and ally sharing; companions; totems and ballistae. See [Mechanics Contracts](README.md) for the index and [pob2-differences.md](../pob2-differences.md) for PoB2 differences.

## Minions

Minion counts read the active skill's own game stats: Raise Zombie (`base_number_of_zombies_allowed` = 10; frozen Chronomancer +5 temp limit -> 15) and Wolf Pack (level-19 `skill_wolf_pack_size = 6` + 1 from quality -> 7; PoB2 reporting 0 does not override game data).

`temporary_minion_limit_+` / `TemporaryMinionLimit` increases caps only on minion skills carrying `Duration` (never permanent minions). Support cost multipliers on minion skills apply once. Minion Splash requires both a minion source and a melee Strike, respecting exclusions and never granting offensive bonuses to the player.

### Skills and Damage Sources

Minions (`calc/minion.rs`, `calc/perform.rs::perform_minions`, `skill_env/minions.rs`) attack with one of their monster's skills selected by 1-based `skillMinionSkill` (preserved across build-code import, WASM `minion_skill`, and export; default 1). Skill types set attack/spell flags, and both the monster skill's own stats and compatible same-group supports apply to the minion. Minion-scoped stats on the summoning gem and its supports ("Minions deal {0}% more damage", Muster counting distinct reviving minion types, etc.) forward via `skill_stats::minion_modifiers` and are suppressed on the player skill itself.

Base damage reads `DefaultMonsterStats.MinionDamage` (`base/monster_scaling.json` `ally_damage` via `cfg.constants.monster_scaling`), with attack skills adding weapon crit chance. Minion attacks scale by the monster skill's `damage_multiplier` and `attack_speed_multiplier` at the minion's level (applying damage multiplier to both base and added damage). For minions that are neither chosen-monster spectres/beasts nor weapon-copying companions, added attack damage also multiplies by `MonsterVarieties.DamageMultiplier` (`calc::env`).

Attribute-per-bracket minion bonuses (`minion_1%_damage_+%_per_X_player_strength`, `active_skill_minion_1%_attack_speed_+%_per_X_player_dexterity`, `minion_1%_area_of_effect_+%_per_X_player_dexterity`, flooring `attr / X`) and `minion_skill_physical_damage_%_to_convert_to_fire` apply only to that skill's minions.

Supporting Fire's volleys per command (`death_from_above_number_of_volleys`) multiply at the end of DPS without inflating single-hit damage. Manifest Weapon copies main-hand melee martial weapon damage, attack speed, and crit chance, spawning nothing if the main hand is not a melee weapon (`skill_env::minions::spawn_minions`).

Spectres and Tamed Beasts keep monster base damage (`monster_damage`), scaled by the table ratio and the summoning skill's inherent multiplier: 1.0 reads `active_skill_hidden_minion_damage_+%_final` authoritatively (including `0`), falling back to `SPECTRE_TAMED_BEAST_INHERENT_DAMAGE` (25%) only on legacy packs lacking the field—never multiplying both.

1.0 minion catalog and mechanic additions:
- `rules/policies/actors-minions.json` registers 10 new 1.0 player minions and links (`BeetleSwarmMinion`, `BloatflyMinion`, `FoulEye`, `LightlessStalker`, `MistRavenCompanion`, `SkitteringStone`, `Squire` / `SquireCompanionPlayer`, `VerisiumCometSpawn`, `VerisiumManifestation`, `WerewolfMinion` -> 42 total).
- **Squire Companion (`SquireCompanionPlayer`) and Holyflame Link (`HolyflameLinkPlayer`)**: Squire runs on an independent minion Actor with 6 dedicated gear slots (`Squire Weapon 1/2`, `Squire Helmet`, `Squire Body Armour`, `Squire Gloves`, `Squire Boots`, persisted in XML `<ItemSet>` and JSON `squire_items`), computing its own Str/Dex/Int, Armour/Evasion/ES/Block, dual-wield weapons, and socketed active attack skill (e.g. `SunderPlayer`, emitting a warning and 0 DPS when unarmed with a weapon-gated attack). Same-group self-buffs (e.g. Rage III) stay scoped to Squire without leaking to the player. `HolyflameLinkPlayer` applies via `BuffKind::Link` (`link_buffs_on_minion`) to damageable minions, granting flat Fire attack damage, `%` of caster max Life as Fire attack damage, and less damage taken (strongest negative wins across duplicate links).
- `The Natural Order` enables `CanCaptureUniqueBeasts` and outputs `UniqueTamedBeastLimit`; when `SummonBeastPlayer` has no manually selected monster and holds this flag, `skill_env::minions::spawn_minions` falls back to imported `<BeastCompanion id="..."/>` (`Build.beast_companion`); random Azmeri Spirit possession mods remain `unmodelled`.
- Offering spike life (`OfferingLife`: `BoneOffering` 35%, `Pain/SoulOffering` 18% × `AllyLife`), recent-offering invulnerability (`OfferingCannotBeDamaged`), companion revive time (`CompanionReviveTime`, 15 s base), reviving-minion revival speed (`MinionRevivalSpeedModifier`), and Emergency Aid (`33255`) companion low-life flask trigger are wired; see [Per-Use Effects and Conditional Views](../calc-outputs.md#per-use-effects-and-conditional-views).

Spectre and Tame Beast skills reserve Spirit only when their selected monster resolves. Support extra reservation, reservation multipliers, and life-reservation conversion require same-group compatibility (e.g. Upwelling requires both `Persistent` and `Buff`; Skeletal Frost Mage has only `Persistent`).

### Inherited Stats and Buffs

Player `Aura` skills also apply to minions ("you and Allies in your Presence", e.g. Discipline), scaled by player aura/buff effect plus minion received buff/aura effect, strongest-wins by name (`calc::buff_pass::auras_on_minion`).

Three additional player -> minion channels exist:
1. `MinionModifier` entries;
2. Ally-only auras ("Allies in your Presence ...", `ExtraAura`, scaled by minion received buff/aura effect);
3. Main-hand weapon sharing ("Companions gain added Attack damage equal to #% of your main hand Weapon's damage", e.g. Catha's Balance -> local main-hand weapon damage only, never rings/global flat, applied to `GainMainHandDmgFromParent` companion attacks via `perform::apply_main_hand_share`).

Minion-only skill buffs also use `ExtraAura`: Pain Offering applies only to minions, scaled by player buff effect plus Offering buff effect (`skill_stats::OFFERING_BUFF_EFFECT`, assuming minions stand in spike radius). "Minions / Companions gain your Strength" (Sturdy Ally) copies final player Strength (+2 max Life per Strength, `calc::minion::LIFE_PER_STRENGTH`). Gigantic minions ("Your Minions are Gigantic", Tangmazu's Thurible `companions_are_gigantic`) gain 20% more Life and 20% more Damage (`perform::apply_gigantic`).

### Spell Level Scaling and Resistances

Minion spells (e.g. Water Djinn's Navira's Fracturing, `ChilledGroundBurstWaterDjinn`) use the spell's own base damage, cast time, crit chance, cooldown, and stored uses rather than minion weapons.

For minion stat sets with fewer than 5 level rows, PoBR computes user-level scaling from per-effectiveness values (`SkillStatSetLevel::per_effectiveness`, `FloatStatsValues`) and `StatSetDef::user_level_scaling` (`IncrementalEffectiveness` / `DamageIncrementalEffectiveness`):

`effectiveness(L) = SkillDamageBaseEffectiveness (3.885209) * BaseEffectiveness * (1 + inc * (L - 1)) * (1 + dmg_inc)^(L - 1)` (`calc::minion::stats_at_user_level`)

Active `base/game_constants.json` exports 44 `GameConstants` fields; only `SkillDamageBaseEffectiveness = 3.885209` is absent and still matches PoB2 (cross-checked at level 1). The `<5 rows` threshold also matches PoB2 because per-row user-level and interpolation columns are absent from exports. Skills with `is_commandable_skill` set `CommandableSkill` (`skill_stats::COMMAND_SKILL`), enabling "with Command Skills" and Bidding bonuses.

Minion base resistances come from `MonsterVarieties -> MonsterTypes -> MonsterResistances` Normal-rarity columns, combined with minion mods, gem/support stats, and auras through `calc::offence::resolve_resistance` (truncate toward zero, default cap 75%, hard cap 90%, floor -200%, overcap). Base resistance enters the minion `ModDb` once; WASM and CLI emit all four resistances, caps, and overcaps per minion (`Minion:<stat>` in reference comparisons). Campaign resistance penalties apply to players only ([game keywords](https://poe2db.tw/us/Keywords)). Companions ([Companion](https://poe2db.tw/us/Companion), [Tame Beast](https://poe2db.tw/us/Tame_Beast)) currently use Normal-rarity resistance columns rather than PoB2's Rare override; captured monster modifiers remain unmodelled.

### Minion-Inflicted Curses

Minion curses assemble from monster `AppliesCurse` skills at minion level (`skill_env::buff_specs::minions::minion_curse_specs`), scaled by the casting minion's curse effect and compatible supports (never the player's), gated by `raiseSpectreEnableCurses` / `summonCompanionEnableCurses` (`SpectreCursesEnabled` / `CompanionCursesEnabled`). Each caster enforces its own curse limit (e.g. Ribrattle `EnemyCurseLimit = 3`), same-name enemy curses keep the strongest post-scaling copy, and total enemy curse slots take the max across casters (`calc::buff_pass`). Temporal Chains action-speed slow and SerpentClanCurse bleed chance remain unmodelled. Spectre/Companion buff toggles (`raiseSpectreEnableBuffs` / `summonCompanionEnableBuffs`) are unregistered because game tables for Vaal Embalmed Bearer's banner (`ABTTProcessionBannerRegen*`) have empty stat sets and level rows.

### Companions and Count Snapshots

Minion spawning runs per remaining enabled socket group after granted-skill deduplication. If two distinct groups still summon the same monster type, PoBR follows the per-group rule (owner decision 2026-10-14): the second group still spawns, adds Companion Life, and reserves Spirit (Companions reserve per group; `MultipleReservation` summons like Spectres [reserve per gem](../calc-outputs.md#spirit-reservation); other skills reserve once across groups) without incrementing `Multiplier:SummonedMinion`. Spirit reservation efficiency reads character counts (e.g. per equipped Idol).

Support-granted buffs belong to each supported skill (distinguished by monster for Companions/Spectres, `buff_specs::supported_skill_buff_name`), with strongest-wins deduplication per buff name; stat-map payloads carrying a fixed `effectName` (e.g. Refraction's "Refractive Plating") share one buff across all supported skills (`stat_map_engine::player_buff_effect_name`). Thus Loyalty supporting 7 distinct Companions yields 7 buffs (`70%` hit sharing), whereas Refraction supporting 3 Banners yields 1 buff (**no in-game test**).

"Per active minion" modifiers (e.g. Hysseg's Claw `damage_+%_per_active_minion`) share one bridged count snapshot (`calc::minion::bridge_count_multipliers`) across player and minions: defaults to spawned `Multiplier:SummonedMinion`, overridden by `multiplierSummonedMinion` (including `0`). `MinionPresenceCount` defaults to the same value unless overridden by `multiplierMinionsInPresence`. Type-specific counts (`ActiveRagingSpiritLimit`, `ActiveSkeletonLimit`, `ActiveGolemLimit`, `ActiveSentinelOfPurityLimit`) count only that minion type. Totem counts follow [Known Deliberate Differences](../pob2-differences.md#known-deliberate-differences).

A selected minion effect with hit damage satisfies damage-requiring supports even if raw game types omit `Damage` (e.g. Fire Djinn's Brand), checking only that selected effect without rewriting raw types.

Storm Mage quality (`minion_maximum_life_%_to_gain_as_maximum_energy_shield`) uses `EnergyShield BASE` + `PercentStat(Life)` (ceiling then ES scaling; **no in-game test**) from the minion's post-buff Life snapshot without borrowing player/other-minion Life or deducting Life; monster inherent 15% ES remains open in [Lich02](../pob2-differences.md#row-by-row-reference-differences-in-the-frozen-corpus).

Generic monster attacks carrying both `Melee` and `Projectile` determine actual projectile-hit status from held weapon context (explicit `base_is_projectile` wins; known unarmed monsters never gain weapon projectile bonuses; raw types still drive support eligibility).

## Auras, Ally Sharing, and Companions

Presence gear auras reach minions via `ExtraAura` (plus a player copy when worded "you and Allies"); ally attack speed on weapons is never local weapon attack speed.

Offering effect queries use the Offering's own skill types even when another main skill is selected (frozen `chronomancer-07`: two 15% nodes scale Pain Offering `83/35` -> `107/45`). Danse Macabre's extra skeleton consumption and player `HitRecently` require explicit state rather than auto-enabling to match PoB2.

"You and Allies in your Presence ..." rules without `onlyAllies` expand into both a player modifier (with the same conditions) and an `ExtraAura` for allies; `onlyAllies` rules skip the player.

Blackened Heart scales its granted Unholy Might per full 100 of the *caster's* final max Mana; Necromantic Conduit forwards that named buff to allies before expansion (never scaling by recipient Mana), applying recipient buff effect once while preserving caster passive provenance and respecting low-Mana, disabled-source, zero-Presence, and no-ally-aura restrictions.

Companion Presence runes (`companions_in_presence_non_skill_base_all_damage_%_to_gain_as_random_element`, `companions_in_presence_base_resist_all_elements_%`) route via ally auras strictly to `Companion` summons (zeroed by zero Presence, hidden recipients, or no-ally-aura; random element uses equal 3-element average; **no in-game test** of range/effect scaling).

Watch How I Do It forwards `MainHandDamageToAllies` via ally aura to attacking recipients using main-hand weapon damage only (excluding player/ring flat damage). "Per distinct Companion" counts distinct enabled active-weapon-set Companion identities with positive spawned count (Manifest Weapon counts as a Companion and obeys Presence, but cannot take damage so adds no `TotalCompanionLife`). Watch How I Do It and Catha retain separate provenance in minion breakdowns.

## Totems and Ballistae

When the selected skill carries `SummonsTotem` or `UsedByTotem`, `calc::totem` outputs single-totem defences and capacity (never auto-multiplying DPS by capacity).

`ActiveSkills.SkillTotemId -> SkillTotemVariations -> MonsterVarieties` loads from `overlay/totem_varieties.json` (Ancestral Warrior's SlamTotem `LifeMultiplier = 1.2`, others `1.0`). Totem level maps via `MinionGemLevelScaling` to `2 * effective_gem_level` (level 20 gem -> level 40 totem; **no in-game test**).

| Output | Formula and Source |
| --- | --- |
| `TotemLife` | `TotemLifeBase = floor(DefaultMonsterStats.AllyLife[level] * LifeMultiplier)`, scaled by `totem_life_+%` INC and `totem_life_+%_final` / `support_totem_life_+%_final` MORE, rounded (`skill::mods::totem_base_modifiers`) |
| `TotemDurationMod` | `(1 + totem_duration_+% / 100) * MORE` |
| `Totem<T>Resist`, `Totem<T>ResistTotal`, `MissingTotem<T>Resist` | `T` in Fire/Cold/Lightning/Chaos; 0% monster base + gem `totem_elemental_resistance_%` / `totem_chaos_resistance_%` (0 below level 13; 75/35 at level 20) + supports; base cap 75% + `totem_maximum_all_elemental_resistances_%`, using player truncation/bounds |
| `TotemArmour` / `TotemEvasion` | `floor(DefaultMonsterStats.Armour/Evasion[level] * MonsterTypes.Armour/Evasion / 100)`; Armour coeff 100 for Spell/Ballista/Ancestral Warrior/Mortar Cannon (0 for Shockwave/Dark Effigy); Evasion coeff 0 for all |
| `TotemEnergyShield` | `EnergyShieldFromLife% * TotemLife + totem_maximum_energy_shield` scaled by `totem_energy_shield_+%` (both base terms currently 0) |

All fields carry derived breakdowns (level-20 Spell Totem base Armour = 418, Evasion = 0; `TotemBlockChance` is omitted because no game table or stat defines it). Unlike PoB2—which hardcodes 40% Elemental / 20% Chaos resist, ignores gem level resistance stats, and gives 0 Armour—PoBR reads game tables (tuned Shockwave Totem `8468096e8b99` `65/30` vs. `40/41`; Grim Pillars `19a4efbb971d` `75/35` vs. `40(75 Fire)/20`; Life matched on all three tested samples).

Totems count as allies in player Presence, receiving player auras and `ExtraAura` (e.g. Purity of Fire) without minion self-buff scaling (`buff_pass::auras_on_minion`; positioning assumption, **no in-game test**).

`ActiveTotemLimit` starts from `base_number_of_totems_allowed` (level-20 Spell Totem = 2) + `ActiveTotemLimit` BASE (attack/spell/melee/ballista bonuses filtered by skill tags), × Ancestral Bond MORE, or `non_modifiable_totem_limit` OVERRIDE (0 if no totem). Capacity only—active count rules live in [Known Deliberate Differences](../pob2-differences.md#known-deliberate-differences).

`base_skill_is_ballistified` / `is_ranged_attack_totem` marks active Ballistae so Mortar Cannon attacks receive Ballista damage/speed and capacity queries include `ActiveBallistaLimit` + host `TotemsAreBallistae` without altering support eligibility (frozen Warbringer08 capacity = `1 base + 1 ascendancy + 2 crossbow + 1 passive = 5` vs. PoB2 `2`).
