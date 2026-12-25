# pobr audit & intake

`pobr audit` runs PoBR's engine-native PoE2 health check in a single offline command:
1. **Pinnacle dewatering (`raw` vs `pinnacle_sustained`)**: strips unsustainable
   temporary buffs, charges, active non-Charm flasks, and inflated enemy-ailment
   overrides, attributing exact DPS inflation per driver.
2. **Engine-native `LineUsage` coverage gate**: reports exact `unparsed` /
   `unmodelled` lines, `inactive_config_hints` with native config keys,
   `unmapped_gem_stats`, `item_errors`, and a deterministic 12-char `gate_key`.
3. **3-layer defense & bottleneck triage**: Avoidance / Mitigation / Recovery,
   elemental resistances checked independently against `cap + overcap` (never
   equalized), CI-aware Chaos floor, Spirit overflow, attributes, and HC Max Hits.

## Common commands

```sh
# Single-shot import + pin + full intake audit
pobr build import share_code.txt -o hero.pobr.json --use --intake

# Full audit on pinned build (default +15% elemental overcap, 0% chaos floor)
pobr audit

# Hardcore audit (+20% overcap, 60% chaos floor, Max Hit + ES-bypass checks)
pobr audit --hc --overcap 20 --chaos-floor 60

# Compact JSON projected to just bottlenecks and coverage gate
pobr audit --compact --fields character,bottlenecks,coverage_gate
```

## Coverage gate workflow

- If `coverage_gate.required` is `true`, inspect `coverage_gate.core_suspects`
  and `coverage_gate.inactive_config_hints` before trusting automated mutations.
- Persisting commands (`what-if --apply`, `solve fix-gaps --apply`) require
  `--ack-coverage-gate <GATE_KEY>` whenever unmodelled core lines exist.
