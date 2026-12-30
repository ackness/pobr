# PoBR from the command line

[Download the CLI](../README.md#download-the-cli) · [Player guide](user-guide.md) · [Session protocol](developer-guide.md#try-a-session)

## Install on Linux or macOS

Use Bash or POSIX `sh` on x86-64 or ARM64. The [installer source](../install.sh) is public. You can also choose a channel and copy the command or download the script in the workbench on the empty **Overview** page or under **Appearance & Engine**.

```sh
# Latest stable v0.2+ release (default)
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash

# Latest beta or release candidate (RC)
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash -s -- --channel beta

# Latest development build (dev / alpha / nightly)
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash -s -- --channel dev

# Exact v0.2+ release tag (for example, macOS binaries on v0.2.0-rc.1)
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash -s -- --version v0.2.0-rc.1
```

| Channel | Tag pattern | Notes |
| --- | --- | --- |
| `stable` (default) | `vX.Y.Z` (`v0.2+`, non-prerelease) | Resolved from GitHub `/releases/latest`. Fails cleanly until a `v0.2+` stable release is published. |
| `beta` (alias: `rc`) | `vX.Y.Z-rc.*`, `vX.Y.Z-beta.*`, or newer `stable` | Includes release candidates so `beta` never falls behind `stable`. |
| `dev` | `vX.Y.Z-dev.*`, `-alpha.*`, `-nightly.*`, `-canary.*`, or newer `beta`/`stable` | Earliest pre-release builds. |

You can also pass `POBR_CHANNEL` or `POBR_VERSION` in the environment (explicit CLI flags take precedence). The installer downloads `SHA256SUMS` from the resolved GitHub Release, verifies that the release includes a prebuilt archive for the current platform (failing without silently downgrading if absent), checks both archive digests, and runs `doctor` before activating `~/.pobr/bin/pobr`. Run `export PATH="$HOME/.pobr/bin:$PATH"` to select it in your current shell, including when you have an older version on your PATH. To make that choice permanent, add the same line to your shell profile.

### Update, switch channels, or remove

Re-run the installer to update in place. It remembers the last channel used in `~/.pobr/channel`, skips downloading when the active version already matches and passes local checksum + `doctor` checks (use `--force` to re-download and re-verify), atomically switches `~/.pobr/bin/pobr` on upgrade, and prunes clean previous `~/.pobr/v*-<target>` directories while leaving any directory containing extra user files untouched.

```sh
# Update using the remembered channel (or stable on a fresh install)
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash

# Switch channels explicitly (updates the remembered channel)
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash -s -- --channel stable

# Force re-download and re-verify the resolved version
curl -fsSL https://raw.githubusercontent.com/ackness/pobr/master/install.sh | bash -s -- --force
```

- The workbench offers [install-cli.sh](https://pobr.win/install-cli.sh). Pass `--channel <stable|beta|dev>`, `--version <tag>`, or `--force` as needed. Each installed version lives under `~/.pobr/<tag>-<target>/` with a shared launcher at `~/.pobr/bin/pobr`. Leave v0.1 in place at `~/.local/bin/pobr` or use the original `/install.sh` URL to manage that installation. The two versions have separate launchers and data.
- Run `~/.pobr/bin/pobr --version` to check the active installation directly. Its launcher sets `POBR_PACK` to the bundled game pack unless you already set it. The installer prints the data directory. Keep the three language files with that pack.
- Passing `--version <tag>` installs that exact release without changing the remembered channel. To uninstall, remove `~/.pobr/bin/pobr`, `~/.pobr/channel`, and the version directory printed at installation. Remove the PATH entry if you added it. Keep your own data and any other versions.
- For a manual download, use `./pobr` from the directory containing the extracted files and set `export POBR_PACK="$PWD/game-pack.json"`. For a [source build](developer-guide.md#toolchain-and-pack-inputs), use `./target/debug/pobr` with `POBR_PACK="$PWD/web/public/data/game-pack.json"`.

## Check the installation

```sh
pobr --version
pobr doctor
pobr --skill list --compact
```

`pobr --version` reports the installed tag without the leading `v` (for example `0.2.0-rc.2`), and `pobr doctor` confirms the bundled game patch. For help with one command, run `pobr calc --help` or `pobr --skill calc`. You can also use `pobr help calc`.

## Import and calculate

Save the raw [Arc Witch example](examples/arc.txt) as `arc.txt` in a working directory. Replace it with a private PoB2 code later. Reading a file keeps the code out of shell history.

```sh
pobr import-code @arc.txt --compact > arc.json
pobr calc -b @arc.json --metrics combined_dps,max_life,fire_res --csv
```

```csv
metric,value,complete,unsupported,excluded,ambiguous,inactive
combined_dps,235.3409090909091,true,0,0,0,0
max_life,1243,true,0,0,0,0
fire_res,75,true,0,0,0,0
```

`import-code` writes a native `BuildSpec` to stdout (pass `--document` to keep the full `BuildDocument` wrapper `{build, meta}` for round-trip inspection and export). Check stderr for import warnings. Keep PoB2 item headers and base names in English. For mixed modifier lines, add `--locale-pack locale-zh-CN.json --locale-pack locale-zh-TW.json`. The game pack already includes English templates. Use `decode-code @arc.txt` to inspect the original document, `import-planner @file.build` for planner JSON, and `export-code` / `export-planner` to write back out.

Pass payloads as inline JSON, `@file`, or `-` for stdin (at most one payload can read stdin). To avoid a temporary file, pipe `import-code` into `calc -b -` as in the [quick start](../README.md#calculate-your-first-build). Explicit `--build` and `--pack` flags override `POBR_BUILD` and `POBR_PACK`. Native game IDs require a pack, while small builds with explicit inputs also work without one.

## Inspect, diagnose, compare, and query the catalog

`inspect`, `diagnose`, `diff`, and `export-*` accept either a bare `BuildSpec` or a full `BuildDocument` (`{build, meta}`).

| Goal | Command | What to check |
| --- | --- | --- |
| Compact build summary | `inspect -b @doc.json` | Character summary, primary metrics, active skill, gear/passive counts, and domain `target_ref` entries |
| Structured coverage & input gaps | `diagnose -b @doc.json [--deep]` | Missing inputs, unsupported/ambiguous items, and optional ablation/refund hotspots with `--deep` |
| Compare two builds | `diff -b @a.json --other @b.json` | Signed metric deltas, structural diffs (passives/bases/supports), and both sides' coverage status |
| Apply patches & emit new build | `apply -b @build.json --patch @patches.json` | Non-destructive patch application producing a new `BuildSpec` on stdout |
| Search official pack catalog | `catalog skills\|supports\|passives\|bases --q <text>` | Offline search with `--tags` (AND filter) and bounded result size (`--top`) |
| Inspect gem & level scaling | `catalog skill <effect_id> [--levels 1,20,21]` | Gem tags, constant & quality stats, and Lv.1–40 per-level scaling table |
| Plan passive tree changes | `plan tree <paths\|power\|refund\|route> -b @build.json` | Shortest paths, node rankings, refunds, or budgeted route/swaps (`--reallocate`; auto-infers class start when `--request` omits `scope`) |

## Test a change without applying it

This example adds ten Intelligence to a character with 300 base mana. The preview should show 320 mana and a gain of 20.

```sh
build='{"base_mana":300}'
patch='{"op":"add_packet","packet":{"instance_id":"example","domain":{"kind":"passive"},"slots":[{"stat_id":"base_intelligence","value":10}]}}'
pobr what-if -b "$build" --patch "$patch" --metrics max_mana --csv
pobr verify -b "$build" --patch "$patch" --metric max_mana --expect up --fail-on-mismatch
```

| Goal | Command | What to check |
| --- | --- | --- |
| Preview a change | `what-if` | Apply one patch or a JSON array of patches together without modifying the build |
| Assert a direction | `verify` | Check `up`, `down`, or `same`. With `--fail-on-mismatch`, a mismatch or incomplete result prints the report and exits 2. |
| Find influential sources | `ablate` | Each delta removes one source from the original build. Effects can overlap, so do not sum them. |
| Rank replacements | `plan supports`, `plan passives`, `plan bases` | Inspect `baseline_complete` and `incomplete` before trusting `ranked`. Run `pobr --skill plan` for candidate shapes. |

## Work with an AI agent

A coding assistant with terminal access can call the CLI directly. Start with `pobr --skill list --compact`. Ask the agent to read the relevant topic, such as `pobr --skill plan`, before proposing changes. For example, give it this task along with your local build and candidate files.

> Load arc.json and evaluate my candidate changes against the same enemy and weapon set. Keep fire resistance at or above 75%. Compare Combined DPS and maximum life, show the cost of each improvement, and set aside incomplete results. Show the proposed changes before editing the original.

Give the agent `eval_batch` requests for independent options and `what_if` for the final delta. Use `verify` to test a direction of change. Check numerical thresholds against the actual metrics. The CLI runs offline. An external agent may transmit the inputs it reads, so choose which files to share.

## Check an Archmage quiver

To isolate one modifier, use level 20 Ice Shot and level 20 Archmage at 1,000 maximum mana. Decode the quiver text and add the resulting native stat to the baseline.

```sh
pobr decode-item --lang en --slot quiver --text 'Benefits granted by Archmage also apply to Attacks' --compact
b='{"skill_level":["IceShotPlayer",20],"base_mana":1000,"active_buffs":[["ArchmagePlayer",20]]}'
p='{"op":"add_packet","packet":{"instance_id":"quiver","domain":{"kind":"clipboard","slot":"quiver","locale":"en"},"slots":[{"stat_id":"archmage_affects_attacks","value":1}]}}'
pobr what-if -b "$b" --patch "$p" --metrics main_hand_avg_hit --csv
```

The game grants 4% extra lightning damage per 100 maximum mana. Here, ten increments turn a 516 hit into 722.4 when the attack becomes eligible. The [regression test](../crates/core/tests/hits.rs) also checks the related cost. The [PoB2 0.26.0 parser](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Data/ModCache.lua#L6672) returned no modifiers for this line in our local check. The result is specific to this modifier and version.

## Automate a session

```sh
pobr --skill session | pobr serve --stdio
```

The [four requests](session.ndjson) open a session, simulate the Intelligence change, evaluate the original build and close the session. Expect four JSON lines. The second reports a gain of 20 mana, the third still reports 300. For an agent or script, keep the process open and use the returned `session_id` for subsequent requests.

- Read one reply per nonblank request. If `ok` is false, inspect `error` before continuing.
- Send `eval_batch` for independent patch lists and check `complete` on each row. Send `eval` with `"sources":true` for source attribution.
- Use `--json` for readable output or `--compact` for a single line. `--csv` works with `calc`, `what-if`, `ablate` and `plan`. Use `--max-output-bytes` to reject oversized responses.

### Inspect a partial result

```sh
pobr calc -b '{"base_life":1234}' --metrics max_life --fields metrics.max_life
pobr calc -b @arc.json --fields source_stats,metrics --compact
```

Dotted paths become literal output keys, such as `"metrics.max_life": 1234.0`. Use zero-based indices like `deltas.0.delta`. For a list such as `ablate`, `--fields id,impact` selects fields per row. Coverage and verification verdicts stay in the output. If no path matches a nonempty report, the command exits 2 with empty stdout. Empty lists remain `[]`.

A successful command can return `complete: false`. Each `calc` CSV row repeats the coverage status and unsupported, excluded, ambiguous, and inactive counts for the whole evaluation. `coverage_gate.inactive` lists known modifiers without eligible targets for the current evaluation. Read `coverage_gate.unsupported`, `coverage_gate.excluded` and `coverage_gate.ambiguous` on both sides of a comparison. The [coverage guide](user-guide.md#read-calculation-coverage) explains missing inputs, random effects and deferred mechanics.

### Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Request handled. Inspect the result for incomplete coverage. |
| 1 | Internal error |
| 2 | Invalid request, failed gate or requested verification failure |
| 3 | Decode error |
| 4 | Missing, damaged or incompatible data |
| 5 | Network error or a live operation blocked by `--offline` |
