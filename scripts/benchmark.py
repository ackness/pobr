"""Replay private PoBR fixtures through the release CLI and headless PoB2 offline."""

import argparse
from collections import Counter
from contextlib import contextmanager, ExitStack
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import platform
import re
import runpy
import shutil
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
DATA = ROOT / "web/public/data"
SCORING = runpy.run_path(str(HERE / "benchmark_metrics.py"))
SUPPORT = runpy.run_path(str(HERE / "benchmark_support.py"))
CASES = runpy.run_path(str(HERE / "benchmark_cases.py"))
PANEL = SCORING["PANEL"]
# An older checkout may not expose every observation in the shared scorecard.
SDK = (ROOT / "packages/sdk/src/index.ts").read_text()
PUBLIC_METRICS = re.findall(r'"([a-z0-9_]+)"', re.search(r"export type MetricId =([^;]+);", SDK)[1])
if not PUBLIC_METRICS or len(PUBLIC_METRICS) != len(set(PUBLIC_METRICS)):
    raise ValueError("Invalid public metric list")
OBSERVATIONS = [*PANEL, "combined_dps", "hit_dps", "main_hand_avg_hit", "combined_aps",
                "minion_dps", "minion_max_life", "minion_avg_hit", "minion_aps"]
METRICS = [key for key in OBSERVATIONS if key in PUBLIC_METRICS]
FIXTURES = runpy.run_path(str(HERE / "benchmark_data.py"))
digest, decode, shared_input, dataset, read_case = (
    FIXTURES[key] for key in ("digest", "decode", "shared_input", "dataset", "read_case")
)


class Failed(Exception):
    """Fixed stage codes only. Engine errors can contain private text."""


@contextmanager
def process(command, cwd=ROOT, lua=False):
    env = os.environ.copy()
    if lua:
        env["LUA_PATH"] = "../runtime/lua/?.lua;../runtime/lua/?/init.lua;;"
        env.pop("CI", None)
    with subprocess.Popen(command, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, env=env) as child:
        def receive():
            for line in child.stdout:
                if not lua or line.startswith(b"@bench@"):
                    return json.loads(line[7:] if lua else line)
            raise RuntimeError("Engine stopped. Check the CLI, LuaJIT and lua-utf8 setup.")

        def call(op, **args):
            request = args if lua else dict(op=op, **args)
            child.stdin.write(json.dumps(request, ensure_ascii=False, separators=(",", ":"),
                                         allow_nan=False).encode() + b"\n")
            child.stdin.flush()
            result = receive()
            if result.get("failed") or result.get("ok") is False:
                raise Failed(op)
            return result if lua else result["result"]

        try:
            if lua and not receive().get("ready"):
                raise RuntimeError("PoB2 initialization failed")
            yield call
        finally:
            child.stdin.close()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
                raise
            if child.returncode:
                raise RuntimeError("Engine exited unsuccessfully")


def elapsed(start):
    return (time.perf_counter_ns() - start) / 1e6


def details(imported, result):
    build = imported["build"]
    gate = result["coverage_gate"]
    summary = imported["summary"]
    metrics = result["metrics"]
    if "armour_before_hit_modifiers" in result.get("skill_use", {}):
        metrics["armour"] = result["skill_use"]["armour_before_hit_modifiers"]
    actor = build.get("active_minion")
    key = None
    if actor:
        # Compare interchange names only within the selected group. Keep the resolved actor for audit.
        meta = imported["meta"]
        groups, index = meta["skillGroups"], meta["mainSocketGroup"] - 1
        gems = groups[index]["gems"] if 0 <= index < len(groups) else []
        keys = {g.get("pobMinionKey", actor[0]) for g in gems if g["enabled"]
                and g.get("skillMinion") == actor[0] and g.get("skillMinionSkill", 1) == actor[2]}
        key = keys.pop() if len(keys) == 1 else actor[0]
    else:
        # A background companion is not the selected actor.
        for metric in SCORING["MINION"]:
            metrics.pop(metric, None)
    coverage = {k: len(gate.get(k, [])) for k in ("unsupported", "ambiguous", "excluded", "inactive")}
    coverage.update(complete=result["complete"], modeled_slots=gate["modeled_slots"],
                    unmatched=summary["unmatched_item_lines"],
                    import_unsupported=len(build.get("import_unsupported", [])))
    reasons = Counter()
    for category in ("unsupported", "excluded"):
        for problem in gate.get(category, []):
            reason = problem["reason"].split(":")[0]
            reasons[category + "." + (reason if re.fullmatch("[a-z0-9_]+", reason) else "other")] += 1
    return dict(level=build["level"], weapon=imported["meta"]["activeWeaponSet"],
                skill=result.get("active_skill_effect") or (result.get("skill_level") or build.get("skill_level") or [None])[0],
                stat_set=build.get("skill_set_index", 0) + 1,
                part=1, minion=key, native_minion=actor[0] if actor else None, attack=actor[2] if actor else 1,
                trigger_status=result.get("trigger_status"), unavailable=result.get("unavailable_metrics", {}),
                scenario_sources=result.get("scenario_sources", {}), condition_sources=result.get("condition_sources", {}),
                hit_rate=result.get("skill_use", {}).get("hit_rate"),
                active_hit_rate=result.get("skill_use", {}).get("active_hit_rate"),
                metrics=metrics, coverage=coverage, reasons=reasons, squire=bool(build.get("has_squire")))


def open_build(stack, cli, *, mechanics=False, **request):
    metrics = METRICS
    if mechanics:
        metrics = [*metrics, *(key for key in ("area_of_effect", "skill_duration") if key in PUBLIC_METRICS)]
    start = time.perf_counter_ns()
    imported = cli(**request)
    sid = cli("open_session", build=imported["build"])["session_id"]
    stack.callback(cli, "close_session", session_id=sid)

    def evaluate(sources=False):
        return cli("eval", session_id=sid, metrics=metrics, sources=sources)

    result = evaluate()
    first = elapsed(start)
    if mechanics:
        for key in ("interval_seconds", "mana_cost"):
            if key in result.get("skill_use", {}):
                result["metrics"][key] = result["skill_use"][key]
    return dict(details(imported, result), first_ms=first), imported, evaluate


def project_wegame(cli, project, payload, doc):
    projection = project("project", bundle=json.loads(payload), doc=doc)
    doc["meta"]["items"] = projection.pop("items")
    code = cli("export_build_code", build=doc["build"], meta=doc["meta"])
    return decode(code.encode()), projection


def audit_projection(native, shared, bridge):
    """Compare actual re-imports, including duplicated rolls and the socket owning each grant."""
    def spirit(build):
        return Counter((p["provenance"]["entity_id"], s["value"]) for p in build.get("packets", [])
                       if "/Sceptres/" in p.get("provenance", {}).get("entity_id", "")
                       for s in p["slots"] if s["stat_id"] == "base_spirit")

    def radius(build):
        unique = set(build.get("unique_radius_jewel_sockets", []))
        return Counter((*grant, grant[0] in unique) for grant in build.get("radius_jewel_grants", []))

    def anoints(build):
        return Counter((node, passive) for node, ids in build.get("socketed_jewel_anoints", []) for passive in ids)

    def selectors(build):
        return Counter((node, slot["stat_id"], slot["value"])
                       for node, packets in build.get("socketed_jewels", [])
                       for packet in packets for slot in packet["slots"]
                       if slot["stat_id"].startswith("unique_jewel_specific_skill_level_+_"))

    for kind, extract in (("sceptre_spirit", spirit), ("radius_grants", radius),
                          ("jewel_anoints", anoints), ("jewel_selector_slots", selectors)):
        before, after = extract(native), extract(shared)
        missing, extra = before - after, after - before
        bridge[kind] = dict(native=before.total(), missing=missing.total(), extra=extra.total())
        if kind != "sceptre_spirit":
            for node, *_ in missing.keys() | extra.keys():
                bridge.setdefault("jewelInputs", {}).setdefault(str(node), "projection_gap")


def replay(row, source, payload, item, cli, pob, project, args, catalog):
    if source == "wegame":
        try:
            with ExitStack() as stack:
                row["native"], doc, evaluate = open_build(stack, cli, op="import_wegame", json=payload)
                times = []
                for step in range(args.warmup + args.repeats):
                    start = time.perf_counter_ns()
                    evaluate()
                    if step >= args.warmup:
                        times.append(elapsed(start))
                row["native"]["warm_ms"] = times
            payload, row["bridge"] = project_wegame(cli, project, payload, doc)
        except Failed as failure:
            row["failed"] = {"bridge": str(failure)}
            return

    xml, code, saved, non_ascii = shared_input(payload)
    row["xml_sha256"] = sha256(xml.encode()).hexdigest()
    row["non_ascii_items"] = non_ascii
    row["saved_minion"] = saved
    order = ("pobr", "pob2") if row["number"] % 2 else ("pob2", "pobr")
    with ExitStack() as stack:
        calls = {}
        for engine in order:
            try:
                if engine == "pobr":
                    row[engine], document, calls[engine] = open_build(stack, cli, op="import_build_code", code=code)
                    row["skill_name_match"] = bool(item.get("main_skill")) and (
                        document["summary"].get("main_skill") == item["main_skill"])
                else:
                    start = time.perf_counter_ns()
                    row[engine] = pob("load", xml=xml)
                    row[engine]["first_ms"] = elapsed(start)
                    calls[engine] = lambda: pob("recalc")
            except Failed as failure:
                row.setdefault("failed", {})[engine] = str(failure)
        if len(calls) != 2:
            return

        times = {key: [] for key in order}
        first_metrics = {}
        first_unavailable = {}
        for step in range(args.warmup + args.repeats):
            for engine in order if step % 2 == 0 else reversed(order):
                try:
                    start = time.perf_counter_ns()
                    result = calls[engine]()
                    latency = elapsed(start)
                except Failed as failure:
                    row.setdefault("failed", {})[engine] = str(failure)
                    return
                if step >= args.warmup:
                    times[engine].append(latency)
                    if engine == "pobr":
                        result = details(document, result)
                if step == args.warmup:
                    first_metrics[engine] = result["metrics"].copy()
                    first_unavailable[engine] = set(result.get("unavailable", {}))
                    row[engine].update(result)
                elif step > args.warmup:
                    cur_unavailable = set(result.get("unavailable", {}))
                    for key, initial in first_metrics[engine].items():
                        current = result["metrics"].get(key)
                        changed_availability = (key in cur_unavailable) != (key in first_unavailable[engine])
                        if changed_availability or (
                                current != initial and (current is None or initial is None or
                                                        not math.isclose(current, initial, abs_tol=1e-8))):
                            row[engine].setdefault("unstable", {})[key] = True
        for engine in order:
            row[engine]["warm_ms"] = times[engine]
        if source == "wegame":
            audit_projection(doc["build"], document["build"], row["bridge"])
        # Request the larger source trace only after the timed calls.
        def evaluate_variant(build):
            sid = cli("open_session", build=build)["session_id"]
            try:
                return cli("eval", session_id=sid, metrics=METRICS, sources=True)
            finally:
                cli("close_session", session_id=sid)

        try:
            trace = calls["pobr"](sources=True)
            row["support"] = SUPPORT["observe"](document, trace, catalog, row.get("bridge"))
            row["route_counts"] = Counter(route["kind"] for entries in trace.get("source_routes", {}).values()
                                          for route in entries)
            if args.mechanics:
                responses = []
                row["link_checks"] = SUPPORT["probe_links"](
                    document["build"], trace, row["support"], evaluate_variant, responses=responses)
                row["link_responses"] = responses
        except Failed:
            row["support_failed"] = True


def paired_case(cli, pob, payload, measure=None):
    xml, code, _, _ = shared_input(payload)
    pair = {}
    with ExitStack() as stack:
        try:
            pair["pobr"], doc, evaluate = open_build(stack, cli, mechanics=True, op="import_build_code", code=code)
            pair["affix_rolls"] = Counter(
                (slot["stat_id"], slot["value"]) for _, _, _, _, active, packets, _ in SUPPORT["equipped_items"](doc)
                if active for packet in packets for slot in packet["slots"])
        except Failed:
            if measure:
                raise
        try:
            start = time.perf_counter_ns()
            pair["pob2"] = pob("load", xml=xml, mechanics=True)
            pair["pob2"]["first_ms"] = elapsed(start)
        except Failed:
            if measure:
                raise
        if measure:
            measure(xml, pair, {"pobr": evaluate, "pob2": lambda: pob("recalc", mechanics=True)})
    return pair


def git(path, *args):
    return subprocess.check_output(["git", "-C", path, *args], text=True).strip()


def harness():
    files = {p.name: digest(p) for p in sorted(HERE.glob("benchmark*"))
             if p.is_file() and p.name not in ("benchmark_compare.py", "benchmark-universe-baseline.json")}
    bridge = (HERE / "benchmark-wegame.ts").read_text(encoding="utf-8")
    for rel in sorted(set(re.findall(r'from "\.\./(web/src/engine/[^"]+)"', bridge))):
        path = ROOT / (rel + ".ts")
        if path.is_file():
            files[rel + ".ts"] = digest(path)
    return files


def verify_runner(files, binary_sha256):
    # The WeGame projector and worker processes may start long after the first input.
    if harness() != files or digest(ROOT / "target/release/pobr") != binary_sha256:
        raise ValueError("Benchmark scripts or CLI changed during replay. Repeat on stable inputs.")


def run(args, *, measure=None):
    cases = CASES["select"](args.only) if args.mechanics else []
    inventory = FIXTURES["snapshot"](args.archives)
    if args.snapshot and json.loads(args.snapshot.read_bytes()) != inventory:
        raise ValueError("Archives differ from the frozen snapshot")
    binary = ROOT / "target/release/pobr"
    pack = DATA / "game-pack.json"
    pin = json.loads((ROOT / "pipeline/data.lock.json").read_bytes())
    want_universe = bool(getattr(args, "universe", False))
    runtime = json.loads(pack.read_bytes())
    meta = runtime["meta"]
    catalog = {s["effect_id"]: "support" if s["is_support"] else "skill" for s in runtime["skill_sets"]}
    if not want_universe:
        del runtime
    if args.mechanics and meta["game_patch"] != CASES["PATCH"]:
        raise ValueError("Review the mechanism fixtures for the new runtime patch")
    if meta["facts_sha256"] != pin["facts_sha256"] or not pin["tag"].startswith("data/" + meta["game_patch"] + "-"):
        raise ValueError("Runtime differs from data lock")
    # ui-catalog.json is only required for WeGame archive projection, not archive-free release runs.
    runtime_files = ("locale-en.json", "locale-zh-CN.json", "locale-zh-TW.json")
    if args.archives:
        runtime_files = ("ui-catalog.json", *runtime_files)
    loaded_locales = {}
    for name in runtime_files:
        payload = json.loads((DATA / name).read_bytes())
        other = payload.get("meta", {})
        if other.get("facts_sha256") != pin["facts_sha256"] or other.get("game_patch") != meta["game_patch"]:
            raise ValueError(f"Runtime file {name} differs from data lock")
        if want_universe and name.startswith("locale-"):
            loaded_locales[name.removeprefix("locale-").removesuffix(".json")] = payload
    lua = shutil.which(args.luajit)
    if not lua or git(args.pob2, "status", "--porcelain"):
        raise ValueError("Expected LuaJIT and a clean PoB2 checkout")
    report = dict(schema=3, pobr=git(ROOT, "rev-parse", "HEAD"), dirty=bool(git(ROOT, "status", "--porcelain")),
                  binary_sha256=digest(binary), data=pin, pob2=git(args.pob2, "rev-parse", "HEAD"),
                  tag=git(args.pob2, "describe", "--tags", "--always"), lua_sha256=digest(Path(lua)),
                  harness=harness(), unavailable_observations=sorted(set(OBSERVATIONS) - set(METRICS)),
                  platform=[platform.system(), platform.machine()], warmup=args.warmup, repeats=args.repeats,
                  limit=args.limit, review_sha256=digest(args.review) if args.review else None, datasets=[])
    report["snapshot_sha256"] = sha256(FIXTURES["canonical"](inventory)).hexdigest()
    report["members_sha256"] = inventory["members_sha256"]
    reviews = json.loads(args.review.read_bytes()) if args.review else {}
    seen = set()
    with ExitStack() as stack, process([binary, "serve", "--stdio", "--pack", pack]) as cli, process(
        [lua, HERE / "benchmark-pob2.lua"], cwd=args.pob2 / "src", lua=True
    ) as pob:
        for locale in ("en", "zh-CN", "zh-TW"):
            cli("load_locale_pack", path=str(DATA / f"locale-{locale}.json"))
        project = None
        for path, entry in zip(args.archives, inventory["archives"], strict=True):
            rows = []
            for source, row, payload, item, stats in dataset(path, seen):
                if source == "wegame" and project is None:
                    project = stack.enter_context(process(["bun", HERE / "benchmark-wegame.ts"]))
                replay(row, source, payload, item, cli, pob, project, args, catalog)
                SCORING["annotate"](row, source, item, stats, reviews.pop(row["id"], {}))
                rows.append(row)
                if len(rows) % 25 == 0:
                    print(source, len(rows), flush=True)
                if args.limit and len(rows) == args.limit:
                    break
            summary = SCORING["summarize"](rows)
            if digest(path) != entry["sha256"]:
                raise ValueError("Archive changed during replay")
            summary["support"] = SUPPORT["summary"](rows)
            if cases:
                summary["inventory_overlap"] = SUPPORT["inventory_overlap"](rows, cases)
            report["datasets"].append(dict(source=source, sha256=entry["sha256"], rows=rows, summary=summary,
                                           evidence=SCORING["evidence"](source)))
            print(source, len(rows), "builds,", summary["failures"], "failures", flush=True)
        if args.mechanics:
            report["mechanics"] = CASES["run"](lambda payload: paired_case(cli, pob, payload, measure), cases)
        if want_universe:
            universe = runpy.run_path(str(HERE / "benchmark_universe.py"))
            report["universe"] = universe["run_universe"](
                cli, runtime, loaded_locales, pin=pin, binary_sha256=report["binary_sha256"],
                quick=bool(args.limit), bd_report=report if report["datasets"] else None,
            )
    if reviews and not args.limit:
        raise ValueError("Unused review records")
    verify_runner(report["harness"], report["binary_sha256"])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archives", type=Path, nargs="*")
    parser.add_argument("--snapshot", type=Path, help="require an exact benchmark_data.py freeze manifest")
    parser.add_argument("--mechanics", action="store_true", help="also run public paired mechanism checks")
    parser.add_argument("--universe", action="store_true", help="also run the full pobr-data universe audit")
    parser.add_argument("--only", action="append", help="restrict --mechanics to a category, subject or case (repeatable)")
    parser.add_argument("--out", type=Path, required=True, help="new private report outside the checkout")
    parser.add_argument("--review", type=Path, help="private review JSON keyed by input SHA-256")
    parser.add_argument("--pob2", type=Path, required=True, help="clean PoB2 checkout")
    parser.add_argument("--luajit", default=os.environ.get("LUAJIT", "luajit"))
    parser.add_argument("--warmup", type=int, default=4)
    parser.add_argument("--repeats", type=int, default=11)
    parser.add_argument("--limit", type=int, help="smoke test only, first N per archive")
    args = parser.parse_args()
    if args.repeats < 1 or args.warmup < 0 or (args.limit is not None and args.limit < 1):
        parser.error("Expected positive sample counts and nonnegative warmup")
    if not args.archives and not args.mechanics:
        parser.error("Provide archives or --mechanics")
    if args.only and not args.mechanics:
        parser.error("--only requires --mechanics")
    FIXTURES["output_path"](args.out)
    report = run(args)
    FIXTURES["write_report"](args.out, report)
    failures = any(d["summary"]["failures"] or any(row.get("support_failed") for row in d["rows"])
                   for d in report["datasets"])
    uni_failed = bool("universe" in report and not report["universe"]["invariants"]["all_passed"])
    return int(failures or uni_failed or any(case["pobr"]["status"] != "pass"
                                             or case["pob2"]["status"] in ("unavailable", "unaligned")
                                             for case in report.get("mechanics", {}).get("cases", [])))


if __name__ == "__main__":
    sys.exit(main())
