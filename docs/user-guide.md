# PoBR User Guide

## Choose where calculations run

The default engine runs in a browser worker. Pasting a build code or opening a local file does not send its contents to a server. Resolving a share link or searching trade makes a network request. Only use a remote calculation endpoint you trust with your build. In **Appearance & Engine**, enter an HTTP(S) base URL or a path such as `/engine`. Use a public endpoint path without credentials, query parameters or fragments. Clear the field to restore local calculation.

Keep raw build codes, WeGame links, backups, user directories and API credentials out of public issue reports. Include a small synthetic example, the version and the unsupported stat IDs when possible.

## Import and evaluate a build

1. Import from **Overview** to create a new build, or choose **New Build** or **Replace current stage** in **Build Library**.
2. Paste a PoB2 code, share link, WeGame bundle or in-game Build Planner v1 JSON. Open or drop a single `.build`, `.json` or plain-text `.txt` file. Press Ctrl+Enter or ⌘+Enter to submit pasted text.
3. Review the class, main skill and unmatched item count. Check **Coverage Gate** for missing mechanics.

WeGame shares show gem levels with linked bonuses included. The editor displays the base level so switching groups applies the bonus once. Check **Configuration** for encounter conditions and **Items** for Squire gear missing from the share.

For local calculations, leave **Appearance & Engine → Optional Remote API Endpoint** blank. To use an HTTP engine, enter a trusted address and select **Save & Check**. The status shows whether the engine is online. A remote engine receives your build data and supports batch evaluation, item decoding and tree planning.

With the local WASM engine, **Copy PoB2 code** shares the current stage including notes, skill groups, equipment text, jewel sockets, passive choices and encounter settings. PoBR stores extra calculation inputs in a `PoBR` XML section. Other tools may discard that section when saving. Use English item text for interoperability with PoB2.

**Export .build** downloads a game plan. The format carries passive and gem IDs, weapon sets and inventory recommendations. The character starts at level 1. Select the class after importing a plan without an ascendancy. Gem level and quality default to 1 and 0 unless a hint such as `Level 18, 12% Quality` specifies them. Equipment suggestions stay in the file and do not contribute stats. Check the export warning for omitted variants, jewels and unsupported gems.

## Edit and compare

The workspace saves in this browser. In **Builds**, choose **Back up workspace** to save every build, stage, note and item vault together. **Restore backup** accepts a complete workspace JSON file up to 16 MiB. Confirming replaces the whole library, including unsaved edits. A single build export belongs in **Import Build**.

Changes to separate stages can merge across tabs. Browsers with Web Locks serialize simultaneous saves. Otherwise, use one editing tab to avoid overwriting changes. If two tabs edit the same stage, saving pauses on conflict. Back up that tab before reloading the saved version. If storage is full, free space and retry. Unreadable data stays intact until you confirm replacement.

**Config → Custom** reports skipped lines. If no line can be decoded, the previous modifiers stay in place.

**Skills** compares support gems against the selected skill group. Enter the gem’s own level and quality, including any change from corruption. Mark a corrupted gem even if its level did not change. Gear and support bonuses are applied separately. PoB2 codes preserve the corruption flag. The game planner export warns when it cannot represent it. Removing or disabling the selected group picks another enabled skill on the current weapon set. With none left, the main skill and its links are cleared. Candidates with incomplete coverage appear separately. A warning counts newly unsupported effects even if a different unsupported effect was removed. **Items → Paste Item** checks compatible slots and compares each replacement before you equip it. For a ring, compare both slots separately. **Tree** shows the current class’s version of each passive. Search and press Enter or Shift+Enter to jump between matches. A click allocates the connected path or warns if the node is unreachable. In **Config**, set the enemy, combat conditions and counts for the encounter you want to compare. For example, enter the number of recent warcries for bonuses that scale with that count.

When pasting equipment, keep the displayed armour, evasion, energy shield, block and Runic Ward totals. Each supplied total already includes local rolls. Changing the base, quality, runes or modifiers in the editor recalculates defences from the base. Quality increases armour, evasion, energy shield and Runic Ward. On PoB imports, matching catalyst and explicit modifier bonuses add before rounding each raw value. Only tagged prefixes and suffixes receive explicit bonuses. Plain clipboard rolls already include them.

In **Compare**, choose a saved stage or pin the current results. The table shows current values minus the reference. Each side keeps its own coverage warning. If a target calculation fails, retry it before reading the differences. Equipment differences count duplicate bases separately.

In **Tree → N-Point Route**, choose a metric and **Refund** to compare connected branches by the change per point. **Reallocate** searches for a net gain with exactly the same number of shared points removed and added. The search samples routes and may miss a better combination. Select a row to center it. Dashed amber marks (−) show refunds, solid green marks (+) show additions, and the dashed blue line previews the hovered path. Apply the preview to save it as one undoable edit.

Runes and Idols are counted separately from the sockets in your active gear. **Wisdom of the Maji** unlocks Bonded bonuses. Refunding it removes them unless you enable the manual override in **Config**.

In **Tree → Jewels**, Prism of Belief follows the named gem when you switch skills. On Mageblood, duplicate Legacies raise the effect of every distinct Legacy. Each grants its bonus once. Each Affinity unlocks one bonus per equipped item with a matching modifier tag. Two matching rolls on one item count once. When the tags are uncertain, Calcs flags the selection and only includes confirmed bonuses. Reimport older builds to recover the gem name and Affinity selections. Select a radius jewel to see its coverage. Violet circles show equipped ranges. The engine and the tree use the same client radii, including radius upgrades. The table counts allocated and total nodes by type. Select a socket ID to preview a dashed comparison circle without changing equipment. From Nothing uses its named keystone as the center. Counts describe geometry only and do not predict Timeless Jewel seed effects.

In **Config**, choose a preset or edit the enemy stats. With an enemy level set, clear armour, evasion, accuracy or ailment threshold to use that level's defaults. Enter `0` for no armour. The tier reads **Custom** when your values differ from the presets.

For hits that can invert elemental resistance, each outcome applies penetration and its floor independently. Calcs shows their weighted average. Rakiata’s Flow requires an empowered attack. Barrage empowers only attacks it can repeat.

In **Config → Quest Rewards**, toggle campaign rewards and Expedition logbook boons or choose one effect per quest. Imported choices use the same controls. PoB2 configuration sets default omitted campaign checkboxes to on when the tree has no reward nodes. Clearing the tree preserves these rewards.

In **Config**, leave an elapsed time blank until the event occurs. Enter `0` for an event now. With Abyssal Wasting on hit, leave **Since your last hit on this target** blank to inspect the first hit. Enter a value under six seconds for a subsequent hit. Blind affects both the enemy’s accuracy and its evasion.

For **Armour Break**, enter the amount already removed from the target’s starting Armour. Leave it at zero for a full break. Enable **Enemy already has Sundered Armour** for subsequent hits against a sundered target. Neither status increases damage over time.

**Target distance** uses metres in the editor and decimetres in BuildSpec. A blank distance assumes a target in your Presence for Presence effects. Distance-based modifiers require a distance. An attack’s accuracy penalty rises from zero at 2 m to its maximum at 9 m. It affects the hit check without reducing bonuses based on Accuracy Rating. Enter the actual distance to check the boundary against the effective radius in **Calcs**.

Intimidate and Consecrated Ground each apply once even if several sources overlap. Runic Influx alternates over 20 seconds. Without a time, hit and damage-over-time projections each use the least mitigation in the cycle. Enter elapsed seconds for a simultaneous snapshot. Enter only Khatal's Rejuvenation stacks from linked remnants collected in the last ten seconds.

Use **Ally in your Presence** for an allied target in range. **Companion in your Presence** also satisfies ally conditions. A generic ally does not grant companion-only bonuses. **Calcs** shows grants per nearby ally before the recipient’s own modifiers. Life and Mana grants use your final pools unless the effect explicitly scales with the ally’s Life. Shared Armour comes from the source item alone. Set a presence condition to include flat Life regeneration on a selected minion.

For a trial change, stage an operation in **Config** and select **Simulate What-If**. Read the before and after results, and check whether the simulation reports incomplete coverage before choosing **Apply to Baseline**. **JSON → Export .json** downloads the editor buffer as written; select **Revert** first if you want to export the currently applied `BuildSpec`.

Enter elapsed seconds in **Config** when you know when an event last happened. This overrides its **Recently** checkbox. The four-second window ends at 4.0 seconds. A longer eight-second bonus can still apply. Mark **Shocked an enemy recently** only for your own shock. The enemy’s current ailments can come from other sources. **Missing energy shield (%)** controls conditions that check remaining shield.

**Minion average hit** measures one hit. **Minion APS** includes speed modifiers and cooldown limits. Multiply the two for **Minion DPS**. For example, 234.6 damage every 1.5 seconds gives 156.4 DPS.

For **Packleader**, set the number of melee attacks used in the last four seconds and the four seconds before that. Both windows count toward damage. Only the recent window or **Pack ordered to attack** lets the pack attack. In **Calcs**, each pack shows its full complement, time between first and last summon, per-member stats and time to revive after a single loss with an idle timer. These group estimates exclude special attacks and do not add to the player's DPS.

For Loyalty or Romira’s Requital, **Missing pack life (%)** limits the damage the supported pack can take from a hit. It defaults to a full pack. The report uses one unblocked, undeflected hit after mitigation. Recoup is the base amount recovered over time. It does not increase the maximum survivable hit.

## Inspect damage and sources

**One skill use** separates upfront and ongoing costs. Level-scaling supports and their level-scaling effects copy the socketed gem’s effective level. Other effects keep their own level. In a native build, set `skill_parent` to that gem and keep the granting support linked. Only skills that explicitly scale ongoing cost with attack or cast speed use that modifier. Channelling can delay the first Rage payment. Life and mana use separate efficiency divisors after conversion. Leave **Upfront skill life cost** blank to calculate it automatically or enter an explicit amount, including zero. The same value drives bonuses based on life spent and flask charge generation.

Choose a skill form to calculate that part of the attack. For strike combinations, **Consecutive Final Strikes available** is a limit. Each finisher takes another action. A selected strike reports its own speed and damage, without averaging the rotation.

Shapeshifting skills activate **Currently shapeshifted**. Select **Changed to animal form recently** only for the first four seconds after a change. A dodge roll and a recent roll are also separate conditions.

**Ancestral Boost** describes the selected use. A blank timer means the linked support is ready. Set seconds since the last boost to model a use during its interval. Count prior self-used Slams for every-second-use effects. Enter time since a rare or unique heavy stun only for the next attack. For Ancestral Advantage, enter time since the last qualifying consumption of Parried only on the next Strike or Slam. Sources do not stack. Strike echoes are listed separately because they can land on other targets. The DPS estimate uses the selected state throughout.

For **Elemental Conflux**, select the active element or choose **Average bonus** to apply one third of the bonus to each element. Leaving it unspecified keeps the effect unresolved.

**Missing mana (%)** sets the current mana for this hit. Enter 0 for full mana. A blank field leaves Pyromantic Pact’s extra fire damage unresolved and shows its normal cost. At 65% mana or higher, Pact doubles both its added cost and its damage per full 100 current mana. Zenith requires more than 90%. Archmage uses maximum mana. Both Pact and Archmage exclude channelling skills.

**Minimum mana to start** can drop to zero while the nominal cost stays the same. Enter seconds since reaching Low Mana for Atmospheric Mana. For Arcane Surge, track the linked skill's spending separately from the character's total. The timer starts when a threshold is reached. Multiple active sources grant one buff.

**Elemental Archon** uses the time since spending maximum mana or starting energy shield recharge, depending on the allocated passive. If a previous Archon ended recently, enter the seconds since losing it too. Triggers during an active buff or recovery period do not refresh it. A non-instant attack ends the buff. **Calcs** shows duration, recovery and current effect.

Runic Ward protects against lethal damage. **Missing Runic Ward (%)** changes the amount available before a hit. It defaults to a full pool. With **Standing on a Leyline** and Ward remaining, **Calcs** shows the drain as a negative rate. Ward recovery stops until you leave the Leyline or it dissipates at zero Ward, ending the damage bonus.

**Leech** in **Calcs** shows one successful hit at its average roll, separately for each hand. The engine applies mitigation, limits the whole hit to 40,000 damage for leech, then applies the enemy's leech resistance. Critical hits have their own cap check. Without an enemy level, amounts are labeled before resistance. Faster leech shortens the duration. Amounts describe one instance, so they do not add to passive regeneration. Select the resource you are already leeching in **Config** for conditional bonuses.

For life reservations, each group uses its own gem quality and rounds up separately. **Life before enemy hit** reflects the remaining pool. For life-dependent defences, set **Missing unreserved life (%)** in **Config**. Enter 0 for full available life. A blank value leaves modifiers requiring the missing amount unresolved. Life before a hit includes recovery triggered before that hit. Recovery on reaching low life is a separate one-time amount before the missing-life cap. Its cooldown starts after activation.

**Calcs → Metrics** shows each flask or charm starting at full charges. In **Config**, choose a charm event or enter seconds since a flask use. With Alchemist's Boon, enable **Ally in your Presence** to see how much Life and Mana each ally receives. Leave the time blank to preview a full-charge use without activating Guard or Bloodwell. Enter 0 for the instant of use. Charges gained from a skill assume an empty flask and the specified upfront life cost. Expected uses include the chance to conserve charges. Each charm keeps its own rolls. Cross-recovery uses the matching flask’s own amount before transfers. The Life and Mana metrics sum one use of each usable charm, without assuming simultaneous triggers. Wildwood Empowerment grants each distinct passive bonus once. Unique charms and ordinary versions of the same base grant different bonuses. A disabled charm can still grant a passive bonus. A chance on kill is reported separately from an active buff. Enter the age of an ignited trail under the target to compare that ground effect with the strongest active Ignite. Enter the original hit by damage type in **Config → Enemy details**. EHP and maximum hit apply enemy damage modifiers and extra damage within Presence before your mitigation. Extra damage counts once. Chance to defend with double Armour weights the two mitigated hits for EHP and keeps the guaranteed max hit unchanged. Rage from an incoming hit, regeneration and a hit that ignites appear separately. Duplicate bases without a clear slot assignment appear in the coverage report.

**Withered stacks** increase damage taken over time, up to 10 stacks. Withering Disintegration also raises chaos hit damage taken and prevents your own damage over time. Your minions keep their own restrictions.

An enabled curse represents a target already affected after the cast delay. **Cursed Ground limit** counts areas. Overlapping areas of one curse take a single curse slot. Select **Enemy outside Cursed Ground** to remove only ground effects. Ordinary curses still apply, in skill order up to the curse limit.

Each Glory skill has its own cost, storage limit and generation events. **Calcs** shows Glory per eligible event. For gains based on monster power, choose **Unique enemy** to include the skill's unique-monster penalty. **Banner planted** activates banner auras. Defiance Banner grants more armour and evasion, plus increased movement speed. The reservation skill keeps its original ID and owns its granted banner and links. Old PoB2 banner Valour values no longer increase their effect.

For a banner that inflicts Exposure, also select **Enemy in banner radius**. For a linked Exposure support, enter the seconds since that skill triggered the matching ailment or warcry hit. Leave the timer blank if it never triggered. The strongest active Exposure per element affects hits, damaging ailments and minions. Enter negative percentages for manual Exposure. Set the exact enemy rarity for reduced Exposure effectiveness. The general **Enemy Rare / Unique** switch does not distinguish the two.

**Projectile path** in **Config** describes one impact. Leave it unspecified if the route is unknown. To inspect the first hit, choose **Set previous hits** with zero prior pierces and chains. Set the fork and terrain switches only for events that already occurred. A regular chain requires a valid next target. The calculator rejects paths blocked by guaranteed piercing or forking. Extra projectiles change the launch count without assuming simultaneous hits on one enemy. For Sione’s Temper, enter Wildshards at the roll. A successful volley adds eight projectiles and spends every shard. Lightning Rod shares the beam’s chain budget. Its actual activations depend on the rods in range.

Weapon bonuses to critical damage change the base. Percentage increases apply to that base together. Dual-wield critical chance and multiplier show the mean across hands. Each hand still deals its own damage. Forced Outcome rerolls a nonzero critical chance, losing a share of the original critical bonus on each failure. A roll with no remaining bonus still triggers critical effects. Each outcome is mitigated before averaging. A ban on rerolls also disables lucky critical chance. Culling Strike adjusts combined DPS for the part of the target’s life the hit can skip. For Culling Strike II, enter the seconds since the supported skill last culled. Its threshold bonus expires at 20 seconds.

A chance to gain Arcane Surge on a critical hit is shown separately. Select **Arcane Surge** after the buff triggers. Its increased cast speed also counts when a support transfers cast speed increases to projectile speed. **Triggered a skill recently** refers to a previous event and does not set a sustained trigger rate.

For Cadiro’s Gambit, select one observed arrow. In patch 1.0, Crescendo adds six chains and Diamond rolls critical hit chance twice, keeping the better roll. Neither the distribution of arrow types nor damage from possible return hits is assumed. The coverage ledger links directly to the missing selection.

In **Config**, select the Mark currently on the target. For Freezing Mark and Voltaic Mark, enter the seconds since activation to inspect the separate damage buff. Leave the time blank if it never triggered or you reapplied the Mark. An active Mark can coexist with its buff on the first activation with Eternal Mark. For Predator’s Mark from Pounce, enter the number of the target’s enemies within 6 metres of it. Socketing another Mark replaces the built-in one. A generic **Marked** target does not identify a skill.

For a spell buff, enter the observed state in **Config**. Clearing its field removes the effect.

- **Mana Tempest** uses 0 while inside, then seconds since leaving. It empowers spells with a mana cost. Attacks need a separate grant. Calcs shows split targets and the extra drain per second added by one use inside the storm. Extra targets do not multiply damage against one enemy.
- **Pinnacle of Power** needs full power charges at activation. Set that count and the elapsed seconds. The buff lasts for its modified duration. It lets fire, cold and lightning contribute to Ignite, Shock and Freeze.
- **Sigil of Power** and **Rite of Restoration** each use their own observed stage while inside. Each stage requires mana spent in the area and at least one second between gains.

In **Config**, enter Frost Bomb pulses after the initial application (0 for the initial Exposure). Set the enemy level so the engine can check the limit. The strongest active Exposure wins for each element. For Electrocuting Arrow, enter seconds since a rod attached to the target. Its bonus ends at expiry or when the target is Electrocuted. Clear these fields when the effects end. Linking either skill alone does not activate it.

For **Charged Shots**, leave the shot number at zero to average the extra damage and mana recovery over one cycle. Enter a shot number starting at 1 for an individual attack. The first tier refunds mana after payment. The cost shown remains the amount needed up front.

For **Infernal Cry** and **Whispers of the Damned**, enter enemy power before modifiers to preview the number of empowered uses per warcry. Select the corresponding empowerment only for an attack that benefits from it. Infernal Cry requires a non-triggered melee attack. Whispers can also empower triggered attacks. Its target count includes the target taking Chaos damage. Linked life loss is shown per other target. A recent warcry, additional uses and echoes do not imply continuous empowerment.

Charge counts in **Config** describe the current hit. PoB2 import and export preserve fixed counts (including zero), automatic maximum charges, and the current mana percentage. Conflicting or duplicate inputs appear under coverage. **Calcs** shows gains per eligible trigger or per minute before storage limits. The chance of an extra charge of the same type is separate from the random roll. With Conduit, select **Ally in your Presence** to see gains per nearby ally. Charge Regulation predicts the next removal using current counts and retention chance.

Fissures and branches are separate counts per use. Creating extra walls or waves does not imply repeated hits on a single target. Impact and expansion delays describe events within a use and leave attack and cast speed unchanged.

**One skill use** shows expected hits and time for a single charge sequence. Set whole charges in **Config** and count only enemies killed during that use. Eviscerate needs a frenzy charge to start. A charge consumed on this use activates recent-consumption bonuses, even if retained. An earlier use can still grant speed but cannot empower a new Spiral Volley. Charge Inhibition blocks consumption. Flicker Strike can hit once without power charges. For Infernal Step, enter Sacrificial Flames before use. You gain one flame before taking fire damage and striking, up to three. After 12 seconds without gaining a flame, start at zero. The sequence includes its opening action and excludes the time needed to regain charges. For Shield Wall, enter the wall's age when it breaks. Destruction by another source before 0.5 seconds reduces damage. Select **Shield Wall Slammed** when your own skill destroys it.

**Movement Speed** applies armour and shield penalties before increases. **Movement at the start of use** applies the skill’s initial penalty to that result. Mobility reduces the penalty for its linked skill only. The value excludes acceleration later in the animation. **Sprinting** turns on sprint-specific modifiers without simulating the sprint animation.

For a random elemental gain, the average hit gives each element equal weight. Ailment and leech estimates use those mean amounts. Weapon bases include hidden damage. A base conversion splits the physical roll before local modifiers. Quality scales only the remaining physical damage and local physical rolls. For splash, enter only the **other enemies** within the displayed radius. The estimate uses the same defences as the primary target and includes area modifiers. Secondary hit DPS stays separate from the primary result.

For a spell socketed in a trigger gem, enter **Observed triggers of this spell per second** in **Config**. Enter 0 for an idle spell. If the rate is unknown, the single hit remains visible and the DPS estimate stays incomplete. An automatic trigger can also use regular, equal events. Supply **Energy events per second** and **Base energy per event** before energy gain modifiers. Each event can trigger the group once. Excess energy is lost. For Invocations or mixed events, use the observed rate.

For a spell with echoes, **Average Hit** measures one impact and **Combined APS** counts casts. **Calcs** shows the echo area separately. Sustained damage assumes a stationary target remains in the area. A chance to echo supplies the expected count when no fixed echoes are granted. A fixed count takes precedence, and a skill with its own pulse rate keeps that rate.

A support can give a skill a cooldown. **Stored skill uses** counts the initial burst. Sustained casts wait for each recharge, rounded up to a server tick. **Calcs** uses the unrounded recharge interval to estimate life recovered when a skill goes on cooldown. Stored uses and repeating buffs do not multiply this recovery. Count skills currently on cooldown separately from different cooldown skills used in the last eight seconds.

PoB2 imports use the format’s default Pinnacle boss when a versioned configuration omits its boss setting. An explicit **No** overrides that default. The number of nearby rare or unique enemies is independent of the target. Magic, rare and unique targets reduce curse, exposure and slow effects by 15%, 30% and 50% respectively.

The active weapon set determines which support gems count toward colour bonuses. Gem Studded includes ties. Crystallised Immunities requires one leading colour. Integrated Efficiency counts only supports connected to the skill, including other gems in its meta skill.

A curse socketed in Blasphemy uses its own quality and support links. The aura uses Blasphemy’s effective level for the magnitude penalty. Keep the aura enabled for a nearby target. Disable the group to evaluate a separate hand-cast copy.

For Trinity, enter total Affinity in **Trinity Resonance**. Each full 30 grants one damage step, up to 300. The quality speed bonus starts at 250.

For Arc, enable **Use a Lightning Infusion** to apply its extra damage and chains for this cast. The pickup timer controls separate eight-second bonuses. **Consumed an infusion recently** refers to an earlier use. Retaining an infusion counts as consumption but reduces the expected number removed. The three elemental limits, infusion duration and extra Combo chance have separate metrics.

For Grasping Wounds and Restraint, maximum hit measures immediate survival. EHP includes the life still owed over four seconds. The chaos hit example shows that loss per second separately.

With critical averaging enabled, each hit uses the magnitude modifiers for its own outcome. Critical-only increases add to ordinary increases. Sustained Poison and Ignite estimate the strongest active rolls. Poison also shows the number of damaging stacks, per-stack DPS and duration. For reflection, **Poisons on you** is an observed count. The per-application estimate uses your own mitigation, without assuming that every reflected poison is already active. **Poisons inflicted in the last 4 s** controls recent-application bonuses.

Bleeding on monsters lasts eight seconds by default and deals 30% of the physical hit per second before mitigation. Check **Enemy moving** or **Bleed aggravated** to double it. The two conditions do not stack. An on-hit chance to aggravate an older bleed is separate from the chance to aggravate a new bleed on application.

Pin, Electrocution, Heavy Stun and Freeze share Immobilisation buildup. A Pin or Electrocution bonus needs a hit with eligible damage. The breakdown shows the damage used for buildup, not an automatic control effect. Set **Enemy shocked** and **Enemy electrocuted** separately. Leave the shock magnitude blank for the base 20% or enter the observed percentage.

For Mountain’s Teachings, enter the stacks held before the hit. An optional time since the last gain expires the whole stack. Armour and resistances apply before the small-hit limit. A mixed hit must qualify as a whole. The gain per enemy Power is a forecast at the current cap.

For Momentum, enter the distance already moved in the current use, excluding teleportation. This overrides **Have Momentum** and affects only hits from that point onward. Enter Rage before spending. The engine caps it at your maximum and shows inherent loss and its start delay separately from skill costs. Rageforged’s expected remaining Rage includes the chance to avoid spending it.

**Decay** is a resource on the target. **Calcs** separates the selected skill’s Decay per hit or per second from Chaos damage over time. For a sustained consumer, enter **Decay per second from other sources** or select **Enemy always has Decay**. The extra damage applies for the fraction of consumption covered, capped at 100%. This estimate assumes one consumer on one target.

The **Debuffs on you** section separates duration, magnitude and avoidance for each affected ailment. Neutral modifiers are omitted.

With a rare-modifier stealing item equipped, set **Stolen rare modifiers** in **Config**. Choose the modifiers actually gained and enter seconds since each kill, or select **No active modifiers**. Leaving this unspecified keeps the effect unresolved. Use the player version of a modifier, which can differ from its monster counterpart. Effects expire at 60 seconds. Scripted effects and auras are excluded.

For Demon Form, leave **Demonflame stacks** blank for the ten-stack preview, or enter 0 when first transforming. The same stack limit applies to spell damage and life loss. **Net life per second** includes passive recovery and ongoing losses, excluding hits and one-time recovery. The cooldown begins when the form ends. For a linked skill that grants Guard to nearby allies, enable **Ally in your Presence** to see how much each ally receives. This leaves your own Guard unchanged.

Linked skills show their own effects per hit. For guaranteed Blind, Debilitate and the Ruby–Emerald jewel’s four-second Exposure, enter the time since your last hit or enable **Assume prior hits for guaranteed effects**. An explicit timer takes precedence. Stolen Sight needs a blinded enemy in your Presence. For active Onslaught, select **Onslaught** or enter the time since a guaranteed trigger. Concurrent sources grant one speed bonus. Daze amplifies stun buildup. Crush lowers physical damage reduction by 15 percentage points, even below zero.

**Average Hit** for an explosion or counterattack measures one trigger with that skill’s links. Weapon attacks require a martial weapon. For Herald of Blood, enter the slain enemy’s accumulated Blood Loss in **Config**. For Herald of Chayula, enter the Decay consumed. Neither explosion uses the weapon’s base damage or supplies a repeat rate. Missing amounts leave those hits unresolved. For Witchtoads, the trigger rate assumes each area is at its limit of activity and every spawn reaches a target. The spawn limit counts simultaneous toads. Herald of Ash shows Ignite DPS per 100 points of overkill. Once the threshold is met, the full overkill amount counts. It stays separate from primary DPS. For Combustion, enter seconds since killing a foe ignited by the linked skill. Its temporary fire damage applies to attacks. Innervate uses the last Shock or Electrocute from the linked skill. Ice Bite uses its last Freeze, with a longer window against Unique enemies. An explicit timer takes precedence over the Ice Bite checkbox. The elemental hit multiplier only measures linked supports. Whispers of Doom permits one more curse and doubles the activation delay. Temporal Chains extends enemy ailments only while applied. It leaves reflected poisons on you unchanged. Slow magnitude is shown before enemy modifiers. When the base value is unavailable, the panel can show a multiplier alone.

For stacking buffs, **Calcs** shows the maximum and time to refill from empty. Select **Lost a Ghost Shroud recently** only if a hit consumed a shroud. For Virtuous Barrier, enter the current Strength, Dexterity and Intelligence Motes in **Config**, including zero. The limits depend on equipped skill gems. Random gains and losses are never assumed.

Select a persistent remnant skill to inspect its generation and pickup effects. Drop counts include extra remnants per eligible event. A duplicate pickup only repeats the reward. A delayed remnant pays out only after the configured time since pickup reaches the support delay. Enter the number of purple flames collected together (up to 10) to include their eight-second damage buff. No stacks are assumed. For the passive that grants regeneration on a recent pickup, enter seconds since collection. Its four-second window starts at pickup, even if the reward is delayed.

In **Calcs → Full DPS**, check the enabled damage groups to include. Imported PoB2 selections are preserved. Changing a checkbox leaves the calculated skill unchanged and supports undo and redo. The total sums the engine’s Combined DPS for the selected groups on the current weapon set. It excludes minion DPS and does not simulate rotations or shared ailment limits. Hit and ailment columns do not necessarily add up to Combined DPS.

In **Calcs → Attribution**, expand an equipment slot, the passive tree, a support, a buff or a jewel to inspect resolved stats and unsupported inputs. Each delta is the engine’s result after removing that source alone, minus the current value. A negative delta means a loss. The tree comparison keeps occupied jewel sockets allocated. Effects can overlap, so do not sum these deltas. Sources without a removal operation show diagnostics only.

## Compare equipment

The item editor lists affixes for the selected base. Choose a prefix or suffix, then pick an available tier. The roll slider controls all values on a hybrid modifier together. The same pool supplies tier badges on rare and magic items. A badge requires an unambiguous roll within one tier and the required item level. A scaled or unresolved line can have no badge.

- In **Items**, choose a metric under **Unequip impact**. Each row shows the change after removing that piece alone. A positive value means the metric improved. Select a row to inspect the slot. A dash means the metric is unavailable in this scenario.
- **Uniques** combines eight fixed examples from patch 1.0.1.2.2 with unique items in the vault. Adjust the sample roll, expand an item to inspect it, and save it or equip it. For other items, use **Trade** with **Uniques only**. **Swap Base** and **Edit Mods** let you build a custom item. Pick a prefix or suffix, an eligible tier and roll, then add a rune and preview before applying edits.
- **Trade** accepts one item, an array or a fetch response containing item details (up to 30 items and 1 MB). Search IDs alone have no item stats. Each replacement is compared with the same equipped build. The resistance target defaults to 75% and can be changed. Requirements show the old and new item values when supplied. A dash means the requirement was unavailable. The comparison does not certify that the character meets those requirements.
- For a live search, select a realm, load or enter a league, then choose optional price and stat filters. **Jewel search** lets you save results for **Tree**. Anonymous searches fetch up to ten items. Access challenges and rate limits stop the request. You can still paste a result from the official site.

Treat incomplete comparisons as estimates. The engine can supply base implicits itself. In that case the preview skips separate implicit rolls to avoid counting the same bonus twice. Unresolved lines and conditional effects can also be excluded.

## Read calculation coverage

The preview implements part of the PoE2 ruleset. An import can succeed while leaving item lines, skills, or effects unresolved. Treat numbers from incomplete evaluations as partial estimates, and check both the baseline and the candidate before interpreting a ranking or what-if delta.

Use **Calcs → Coverage** to tell what can change the result.

- **Needs input** links to the missing field in **Config**. Enter the observed value or leave it unresolved. For Headhunter, an empty list means no stolen effects are active.
- **In-game rolls** covers random outcomes such as shrine buffs or possession that the engine cannot simulate. Both categories leave the result incomplete.
- **Text & Jewels** shows unmatched or ambiguous item text. Check the import summary for the original lines.

The CLI reports these cases as `missing_scenario_input:<field>` and `in_game_random_effect` in `coverage_gate.unsupported`. **Attribution** also links to the missing fields.

## Use the CLI

After [building the CLI](developer-guide.md#toolchain-and-pack-inputs), try these offline commands from the repository root. They need no game pack.

```sh
./target/debug/pobr --skill list --compact
./target/debug/pobr calc --help
./target/debug/pobr calc -b '{"base_life":1234}' --metrics max_life --fields metrics.max_life
./target/debug/pobr calc --metrics max_life,max_mana --csv
./target/debug/pobr --skill session | ./target/debug/pobr serve --stdio
```

Use `--skill <topic>` or `help <topic>` for examples. Pass a partial `BuildSpec` as inline JSON, `-b @build.json` or `-b -` for stdin. Only one payload can read stdin. For native game IDs, run `./target/debug/pobr doctor --pack game-pack.json` and pass the same pack to your calculation. Explicit `--build` and `--pack` options override `POBR_BUILD` and `POBR_PACK`.

Use `decode-code @code.txt` to inspect a PoB2 code. To calculate it, pipe the `BuildSpec` from `import-code` to `calc` with the same game pack for both commands.

```sh
export POBR_PACK=game-pack.json
./target/debug/pobr import-code @code.txt --compact | ./target/debug/pobr calc -b - --json
```

You can also pass a code directly or use `import-code -` for stdin. Add `--locale-pack locale-en.json` for matching English item templates. Check stderr for import warnings and `coverage_gate` for unresolved inputs.

Use `--csv` for `calc`, `what-if`, `ablate` or `plan`. Each `calc` row includes the metric, its value, the build's `complete` verdict and counts of unsupported and ambiguous inputs. For full diagnostics choose `--json` or single-line `--compact`. Use `--max-output-bytes` to fail before writing an oversized report.

`--fields` selects JSON fields. Dotted paths become literal output keys, so the example returns `"metrics.max_life": 1234.0`. Use a zero-based index such as `deltas.0.delta` for nested arrays. On a list like `ablate`, `--fields id,impact` selects fields per row. The output retains matching fields and any coverage or verification verdicts. If no path matches, the command exits 2 with empty stdout. An empty list still returns `[]`. To inspect stat inputs, request `calc --fields source_stats,metrics`.

The `--skill session` command prints the [session example](session.ndjson). Pipe it to `serve --stdio` and read one reply per nonblank request. If `ok` is false, inspect `error` and continue on the next line. For `eval`, add `"sources":true` to include source stats. For independent changes, use `eval_batch` and check `complete` per row. See [the session guide](developer-guide.md#try-a-session) for the request format.
