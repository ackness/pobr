# PoBR from the command line

[Download the CLI](../README.md#download-the-cli) · [Player guide](user-guide.md) · [Session protocol](developer-guide.md#try-a-session)

Start in the directory containing `pobr` and the extracted data from the same release. If you [built from source](developer-guide.md#toolchain-and-pack-inputs), use `./target/debug/pobr` and the files under `web/public/data/`.

## Check the installation

```sh
./pobr --version
./pobr doctor --pack game-pack.json
./pobr --skill list --compact
```

The first release candidate reports `0.2.0-rc.1` and patch `1.0.1.2.2`. For help with one command, run `./pobr calc --help` or `./pobr --skill calc`. You can also use `./pobr help calc`.

## Import and calculate

Save the raw [Arc Witch example](examples/arc.txt) as `arc.txt` alongside the CLI. Replace it with a private PoB2 code later. Reading a file keeps the code out of shell history.

```sh
export POBR_PACK="$PWD/game-pack.json"
./pobr import-code @arc.txt --locale-pack locale-en.json --compact > arc.json
./pobr calc -b @arc.json --metrics combined_dps,max_life,fire_res --csv
```

```csv
metric,value,complete,unsupported,ambiguous
combined_dps,235.3409090909091,true,0,0
max_life,1243,true,0,0
fire_res,75,true,0,0
```

`import-code` writes a native `BuildSpec` to stdout; check stderr for import warnings. Repeat `--locale-pack` for mixed-language item text, and use `decode-code @arc.txt` to inspect the original document. Keep the original code if you want to edit or re-export the build later.

Pass payloads as inline JSON, `@file`, or `-` for stdin (at most one payload can read stdin). To avoid a temporary file, pipe `import-code` into `calc -b -` as in the [quick start](../README.md#calculate-your-first-build). Explicit `--build` and `--pack` flags override `POBR_BUILD` and `POBR_PACK`. Native game IDs require a pack, while small builds with explicit inputs also work without one.

## Test a change without applying it

This example adds ten Intelligence to a character with 300 base mana. The preview should show 320 mana and a gain of 20.

```sh
build='{"base_mana":300}'
patch='{"op":"add_packet","packet":{"instance_id":"example","domain":{"kind":"passive"},"slots":[{"stat_id":"base_intelligence","value":10}]}}'
./pobr what-if -b "$build" --patch "$patch" --metrics max_mana --csv
./pobr verify -b "$build" --patch "$patch" --metric max_mana --expect up --fail-on-mismatch
```

| Goal | Command | What to check |
| --- | --- | --- |
| Preview a change | `what-if` | Apply one patch or a JSON array of patches together without modifying the build |
| Assert a direction | `verify` | Check `up`, `down`, or `same`. With `--fail-on-mismatch`, a mismatch or incomplete result prints the report and exits 2. |
| Find influential sources | `ablate` | Each delta removes one source from the original build; effects can overlap, so do not sum them. |
| Rank replacements | `plan supports`, `plan passives`, `plan bases` | Inspect `baseline_complete` and `incomplete` before trusting `ranked`. Run `./pobr --skill plan` for candidate shapes. |

## Automate a session

```sh
./pobr --skill session | ./pobr serve --stdio
```

The [four requests](session.ndjson) open a session, simulate the Intelligence change, evaluate the original build and close the session. Expect four JSON lines. The second reports a gain of 20 mana, the third still reports 300. For an agent or script, keep the process open and use the returned `session_id` for subsequent requests.

- Read one reply per nonblank request. If `ok` is false, inspect `error` before continuing.
- Send `eval_batch` for independent patch lists and check `complete` on each row; send `eval` with `"sources":true` for source attribution.
- Use `--json` for readable output or `--compact` for a single line. `--csv` works with `calc`, `what-if`, `ablate` and `plan`. Use `--max-output-bytes` to reject oversized responses.

### Inspect a partial result

```sh
./pobr calc -b '{"base_life":1234}' --metrics max_life --fields metrics.max_life
./pobr calc -b @arc.json --fields source_stats,metrics --compact
```

Dotted paths become literal output keys, such as `"metrics.max_life": 1234.0`. Use zero-based indices like `deltas.0.delta`. For a list such as `ablate`, `--fields id,impact` selects fields per row. Coverage and verification verdicts stay in the output. If no path matches a nonempty report, the command exits 2 with empty stdout. Empty lists remain `[]`.

A successful command can return `complete: false`. Read `coverage_gate.unsupported` and `coverage_gate.ambiguous` on both sides of a comparison. The [coverage guide](user-guide.md#read-calculation-coverage) explains missing inputs and random effects.

### Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Request handled. Inspect the result for incomplete coverage. |
| 1 | Internal error |
| 2 | Invalid request, failed gate or requested verification failure |
| 3 | Decode error |
| 4 | Missing, damaged or incompatible data |
| 5 | Network error or a live operation blocked by `--offline` |
