//! Built-in command help and executable examples, available without game data.

use serde_json::json;

use crate::{CliErr, Options, bad_request};

pub(super) fn render_skill(g: &Options) -> Result<(), CliErr> {
    let topic = g.operand.unwrap_or("overview").trim();
    if topic == "list" {
        let topics: Vec<_> = TOPICS.iter().map(|(name, _)| *name).collect();
        return g.emit(&json!({"topics": topics}), || {
            format!("topics: {}\n", topics.join(", "))
        });
    }
    let (_, text) = TOPICS
        .iter()
        .find(|(name, _)| *name == topic)
        .ok_or_else(|| {
            bad_request(format!(
                "unknown skill topic `{topic}` (run `pobr --skill list`)"
            ))
        })?;
    g.emit(&json!({"topic": topic, "text": text}), || {
        (*text).to_owned()
    })
}

const TOPICS: &[(&str, &str)] = &[
    ("overview", "\
# pobr
Run pobr --skill list, pobr --skill <topic> or pobr <command> --help.
Try pobr --skill session | pobr serve --stdio for an offline example.

  --version    Print the CLI version
  doctor          Check rules and an optional --pack game-pack.json
  calc            Evaluate a build with --metrics combined_dps,max_life
  inspect         Compact build dossier with metrics, gear, passives and coverage
  diagnose        Deterministic pre-checks (--deep adds ablation and refund hints)
  diff            Compare two builds (-b @base --other @target)
  what-if         Compare a --patch with the unchanged baseline
  apply           Apply --patch CoW and output deltas plus updated BuildSpec
  verify          Test a change with --expect up|down|same
  ablate          Measure the effect of removing each source
  plan            Rank supports, passives, bases or tree (paths|power|refund|route)
  catalog         Offline search for skills, supports, passives, bases, monsters or skill levels
  decode-item     Read clipboard text with a game pack
  decode-code     Inspect a PoB build code
  import-code     Convert a PoB build code to BuildSpec (--document for full BuildDocument)
  import-planner  Convert a .build planner JSON to BuildSpec (--document for BuildDocument)
  export-code     Export a BuildDocument JSON to a PoB build code
  export-planner  Export a BuildDocument JSON to .build planner JSON
  serve           Process NDJSON with --stdio

Use -b/--build or POBR_BUILD for BuildSpec JSON and --pack or POBR_PACK for native IDs.
Payloads accept inline input, @file or - for stdin. Use --offline to block live commands.
One-shot output defaults to --format auto (CSV tables and key: value summaries).
Use --csv for calc, what-if, ablate or plan.
Use --json or --compact with --fields a,b.c and --max-output-bytes N for scripts.
If no requested field matches a nonempty report, the command exits 2 without output.
Check complete and coverage_gate before interpreting a result.
"),
    ("doctor", "pobr doctor [--pack game-pack.json]
Without a pack, this checks the built-in rules only.
"),
    ("calc", r#"pobr calc -b '{"base_life":1234}' --metrics max_life --fields metrics.max_life --compact
pobr calc -b @build.json --metrics max_life,max_mana --csv
CSV repeats the evaluation's complete flag and unsupported, excluded, ambiguous, and inactive counts on every row.
Use a partial BuildSpec. Inspect inputs, first-hit stages, Barrage actions and group costs with --fields source_stats,source_routes,hit_breakdown,barrage_comparison,buff_stats,spirit_budget,metrics.
An unknown Spirit budget can still have a known_reserved lower bound. Read issues, minimum_shortfall and breakdown before changing sockets or choosing a bound monster by native id.
Inspect coverage_gate.unsupported[].reason and coverage_gate.excluded[].reason. Set missing_scenario_input fields in scenario.
coverage_gate.inactive records known modifiers without eligible targets in the current evaluation. These do not block completeness.
coverage_gate.excluded holds intentional exclusions (in_game_random_effect, complex_mechanic, unmodeled_alternate_tree).
These are not configuration requests. Their other modifiers still count.
"#),
    ("explore", "Use what-if for deltas, verify for a pass/fail check and ablate for per-source impact.
None changes the baseline.
"),
    ("what-if", "pobr what-if -b @build.json --patch @changes.json --metrics max_life,max_mana
Pass one patch or an array applied together. Use eval_batch over stdio for independent rows.
"),
    ("verify", "pobr verify -b @build.json --patch @changes.json --metric max_life --expect up --fail-on-mismatch
Use up, down or same. With --fail-on-mismatch, a mismatch or incomplete coverage exits 2 after the report.
"),
    ("ablate", "pobr ablate -b @build.json --metric max_life
Impact is the baseline minus the value without one source. Check complete on each row.
"),
    ("plan", r#"pobr plan supports -b @build.json --candidates @links.json --metric combined_dps --top 10
pobr plan passives -b @build.json --candidates '[123,456]' --metric max_life
pobr plan bases -b @build.json --slot shield --candidates @base-ids.json
pobr plan tree <paths|power|refund|route> -b @doc.json --metric combined_dps --budget 5
Supply an array of support packets or {"gem":"<id>","buffs":[]}, passive graph IDs or base IDs.
For `plan tree`, pass --request @tree-req.json or omit it to infer TreeScope from GamePack.
Check baseline_complete. Only complete candidates enter ranked. Inspect incomplete separately.
"#),
    ("inspect", "pobr inspect -b @doc.json --json [--pack game-pack.json] [--locale-pack locale-zh-CN.json --lang zh-CN]
Accepts either a BuildDocument ({build, meta}) or bare BuildSpec JSON.
Returns character summary, skills, gear, key passives, primary metrics, and coverage breakdown.
"),
    ("diagnose", "pobr diagnose -b @doc.json --json [--deep]
Deterministic checks for missing main skill, uncapped resists, missing scenario inputs, and coverage gaps.
Pass --deep to include top-5 ablation impacts and lowest-cost refundable passive cuts.
"),
    ("diff", "pobr diff -b @base.json --other @target.json [--metrics combined_dps,ehp,max_life] [--csv|--json]
Computes delta = target - base across metrics plus passive, base item, support, and buff diffs.
Inspect base_complete and target_complete before interpreting deltas.
"),
    ("apply", "pobr apply -b @build.json --patch @changes.json --json [--metrics combined_dps,max_life]
Statelessly applies BuildPatch[] on a CoW clone and emits both what_if deltas and the updated BuildSpec.
"),
    ("catalog", r#"pobr catalog <skills|supports|passives|bases|monsters> --pack game-pack.json [--q text] [--tags a,b] [--slot weapon_main] [--top 20]
pobr catalog monsters --q <name-or-native-id> --pack game-pack.json --json
Monster search covers native identities. It cannot establish capture eligibility.
pobr catalog skill <effect_id> --pack game-pack.json [--set-index 0] [--levels 1,10,20,21] [--json|--csv]
Offline read-only lookup over GamePack (+ optional --locale-pack and --lang).
"#),
    ("export", "pobr import-code @code.txt --document --pack game-pack.json > doc.json
pobr export-code @doc.json --pack game-pack.json [--locale-pack locale-en.json]
pobr export-planner @doc.json --pack game-pack.json [--locale-pack locale-en.json]
Use --document on import-code / import-planner to preserve BuildMeta for export round-trips.
"),
    ("schema", r#"Core machine ops (identical across CLI, `serve --stdio`, and `pobr-wasm`):
- inspect / diagnose / diff / apply_patches: accept BuildSpec (+ optional BuildMeta), emit domain TargetRef.
- catalog: kind in [skills, supports, passives, bases, monsters], tags are AND-matched, limit capped at 100.
- skill_detail: returns gem_tags, skill_types, constant_stats, quality_stats, and 1..40 level progression.
- plan_tree: modes [paths, power, refund, route]; empty scope infers starts from GamePack.
Always verify `complete` and `coverage_gate` before recommending changes.
"#),
    ("decode-item", "pobr decode-item --pack game-pack.json --slot shield --lang zh-CN --locale-pack locale-zh-CN.json --text -
Use en, zh-CN or zh-TW. Check each line's status for ambiguous and unmatched text.
"),
    ("decode-code", "pobr decode-code <code|@file|->
Use import-code to get a build for calc.
"),
    ("import-code", "pobr import-code <code|@file|-> [--pack game-pack.json] [--locale-pack locale-en.json]
pobr import-code @code.txt --compact | pobr calc -b - --json
Use the same POBR_PACK for both commands. Keep PoB2 item headers in English.
Repeat --locale-pack to add zh-CN and zh-TW modifier lines to the built-in English templates.
BuildSpec JSON includes import_unsupported. Check stderr for unmatched and unsupported counts.
For summary and metadata, use import_build_code over stdio.
"),
    ("serve", r#"pobr serve --stdio [--pack game-pack.json]
Send one JSON request per line (1 MiB maximum). Read ok and result or error before continuing.
{"op":"open_session","build":{"base_mana":300}}
{"op":"eval_batch","session_id":1,"metrics":["max_mana"],"patches":[[],[{"op":"allocate_passive","graph_id":1}]]}
{"op":"close_session","session_id":1}
Use result.session_id from open_session. Read values in metric_ids order and check complete per row.
Without a game pack the passive row is incomplete. Use eval with "sources":true to inspect stat inputs.
Other operations include load_pack, load_locale_pack, apply_patch, what_if, plan_supports,
plan_passives, plan_base_items, plan_tree, decode_item, decode_code, import_build_code,
export_build_code, import_planner_file, export_planner_file and import_wegame.
"#),
    ("session", include_str!("../../../docs/session.ndjson")),
    ("exits", "exit codes: 0 ok | 1 internal | 2 bad_request/gate/mismatch | 3 decode | 4 data | 5 network/--offline\n"),
];
