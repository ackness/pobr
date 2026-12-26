//! Concise built-in progressive `--skill` guide (works with zero game data).

pub fn render_skill(topic: &str) -> Result<&'static str, String> {
    match topic.trim() {
        "" | "overview" => Ok(OVERVIEW),
        "list" => Ok("topics: overview, calc, explore, plan, serve, exits\n"),
        "calc" => Ok(CALC),
        "explore" => Ok(EXPLORE),
        "plan" => Ok(PLAN),
        "serve" => Ok(SERVE),
        "exits" => Ok(EXITS),
        other => Err(format!(
            "unknown skill topic `{other}` (run `pobr --skill list`)"
        )),
    }
}

const OVERVIEW: &str = "\
# pobr (Next-Gen Core-Driven CLI)
Dual-audience CLI for humans and AI agents over PoBR's native Rust core.

## Mental Model
- 100% offline core (`--offline` hard-blocks any live command with exit 5).
- Token-hygienic output (`--format auto`: RFC-4180 CSV for tables, concise `key: value` for summaries).
- Use `--json`/`--compact`, `--fields a,b.c` (always preserves `complete` & `coverage_gate`),
  `--max-output-bytes N`, and `@file` or `-` for stdin payloads.
- Always check `complete` and `coverage_gate` before trusting rankings or advice.

## Commands
- `pobr doctor [--pack <game-pack.json>]`           Verify binary, rules, and pack readiness
- `pobr calc -b <build.json|-> [--metrics ...]`     Evaluate metrics + honest `coverage_gate`
- `pobr what-if -b <build> --patch <@file|json>`    Zero-residue CoW delta simulation
- `pobr verify -b <build> --patch <p> --metric <m> --expect <up|down|same> [--fail-on-mismatch]`
- `pobr ablate -b <build> --metric <m>`             Leave-one-out impact ranking (CSV)
- `pobr plan supports -b <build> --candidates <@file> [--metric ...] [--top N]`
- `pobr decode-item --pack <pack> --slot <slot> --text <line|@file|->`
- `pobr decode-code <code|@file|->`                 Bounded PoB Build Code decoder
- `pobr serve --stdio [--pack <pack>]`              Persistent NDJSON daemon (HeadlessWrapper style)

Run `pobr --skill list` for drill-down topics.
";

const CALC: &str = "calc: evaluates typed metrics via core immutable pipeline and always reports `complete` + `coverage_gate`.\n";
const EXPLORE: &str = "explore: `what-if`, `verify --fail-on-mismatch`, and `ablate` run CoW over `eval_batch` without mutating the build.\n";
const PLAN: &str = "plan supports: ranks support candidates via one `eval_batch` call; incomplete candidates are segregated, never ranked as complete.\n";
const SERVE: &str = "serve --stdio: reads 1 JSON command per line (<=1 MiB) and writes 1 JSON reply per line: open_session, apply_patch, eval, eval_batch, plan_supports, plan_tree, decode_item, decode_code, close_session.\n";
const EXITS: &str = "exit codes: 0 ok | 1 internal | 2 bad_request/gate/mismatch | 3 decode | 4 data | 5 network/--offline\n";
