"""Untimed, per-occurrence affix tests against a private benchmark and its original archives."""

import argparse
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from contextlib import contextmanager, ExitStack
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import runpy
import shutil
import sys
import zlib

HERE = Path(__file__).resolve().parent
RUN = runpy.run_path(str(HERE / "benchmark.py"))
EDIT = runpy.run_path(str(HERE / "benchmark_ablation.py"))
DATA, SUPPORT, FIX = RUN["DATA"], RUN["SUPPORT"], RUN["FIXTURES"]
BINARY = HERE.parent / "target/release/pobr"
# Probe every public scalar, including utility, recovery and secondary damage.
METRICS = RUN["PUBLIC_METRICS"]


@contextmanager
def session(cli, build):
    sid = cli("open_session", build=build)["session_id"]
    try:
        yield sid
    finally:
        cli("close_session", session_id=sid)


def batch(cli, sid, patches):
    result = cli("eval_batch", session_id=sid, metrics=METRICS, patches=patches)
    values = result["values"]
    if result["metric_ids"] != METRICS or len(values) != len(patches) * len(METRICS):
        raise ValueError("Unexpected batch shape")
    for pos in result.get("unavailable_indices", []):
        if not 0 <= pos < len(values):
            raise ValueError("Invalid availability index")
        values[pos] = None
    return [(values[i * len(METRICS):(i + 1) * len(METRICS)], result["complete"][i],
             result["unsupported_counts"][i], result["excluded_counts"][i]) for i in range(len(patches))]


def outcome(result):
    gate = result["coverage_gate"]
    unavailable = result.get("unavailable_metrics", {})
    values = [None if k in unavailable else result["metrics"][k] for k in METRICS]
    if any(not RUN["SCORING"]["numeric"](v) for k, v in zip(METRICS, values) if k not in unavailable):
        raise ValueError("Non-finite measurement")
    return values, result["complete"], len(gate["unsupported"]) + len(gate["ambiguous"]), len(gate.get("excluded", []))


def changes(before, after):
    delta, availability = {}, []
    for key, a, b in zip(METRICS, before, after, strict=True):
        if a is None or b is None:
            if a != b:
                availability.append(key)
        elif not math.isclose(a, b, abs_tol=1e-8, rel_tol=1e-9):
            delta[key] = b - a
    return delta, availability


def targets(doc, observed):
    entries = []
    for _, item, _, _, active, packets, issues in SUPPORT["equipped_items"](doc):
        if active:
            entries.extend((item, target) for target in packets + issues)
    seen = set()
    for (item, target), (identity, state) in zip(entries, observed, strict=True):
        stats = sorted(s["stat_id"] for s in target.get("slots", []))
        key = SUPPORT["signature"](stats) if stats else None
        instance = target["instance_id"]
        if key != identity or instance in seen:
            raise ValueError("Inconsistent affix inventory")
        seen.add(instance)
        yield item, target, dict(instance=instance, key=key, stats=stats, state=state)


def evaluate(cli, build, check_batch=False):
    with session(cli, build) as sid:
        result = cli("eval", session_id=sid, metrics=METRICS)
        measured = outcome(result)
        if check_batch and batch(cli, sid, [[]])[0] != measured:
            raise ValueError("Fresh batch differs from single evaluation")
        return measured, result


def probe(cli, doc, xml, row):
    build = doc["build"]
    with session(cli, build) as sid:
        trace = cli("eval", session_id=sid, metrics=METRICS, sources=True)
        baseline = outcome(trace)
        saved = row["pobr"]
        current = RUN["details"](doc, dict(trace, metrics=trace["metrics"].copy()))
        if (any(current.get(k) != saved.get(k) for k in ("skill", "weapon", "stat_set", "part", "minion", "attack"))
                or any(current["metrics"].get(k) != v for k, v in saved["metrics"].items())
                or any(current["unavailable"].get(k) != saved["unavailable"].get(k) for k in saved["metrics"])):
            raise ValueError("Current baseline differs from the reference run")
        observed = SUPPORT["observe"](doc, trace, {}, row.get("bridge"))["affix"]
        if observed != row["support"]["affix"]:
            raise ValueError("Source inventory differs from the reference run")
        entries = list(targets(doc, observed))
        variants = [EDIT["without"](build, t) for _, t, _ in entries]
        patches = [[dict(op="remove_packet", instance_id=case["instance"])]
                   for (_, _, case), (_, mode) in zip(entries, variants, strict=True) if mode == "packet"]
        first, *rows, last = batch(cli, sid, [[], *patches, []])
        if first != baseline or last != baseline:
            raise ValueError("Batch changed its baseline")
        patched = dict(zip((p[0]["instance_id"] for p in patches), rows, strict=True))
    expected = defaultdict(lambda: defaultdict(list))
    results = []
    for index, (owner, _, case) in enumerate(entries):
        variant, mode = variants[index]
        case["mode"] = mode
        state, _ = evaluate(cli, variant, check_batch=mode != "packet")
        if mode == "packet" and patched[case["instance"]] != state:
            case["failure"] = "batch_disagreement"
        delta, availability = changes(baseline[0], state[0])
        case.update(delta=delta, availability=availability, complete=state[1], xml=False)
        if mode == "diagnostic" and (delta or availability or state[2] + 1 != baseline[2]):
            case["failure"] = "diagnostic_not_isolated"
        expected[owner][EDIT["fingerprint"](variant)].append(index)
        results.append(state)

    def decode(code):
        try:
            return cli("import_build_code", code=code)
        except RUN["Failed"]:
            return None

    candidates = []
    for i, imported, data, positions in EDIT["isolate"](xml, expected, decode):
        case = entries[i][2]
        actual, result = evaluate(cli, imported["build"])
        if actual != results[i]:
            case["failure"] = "xml_disagreement"
        case.update(xml=True, xml_sha256=sha256(data).hexdigest(), lines=positions)
        if case["mode"] != "coupled" and not case.get("failure"):
            candidates.append((case, zlib.compress(data, 1), RUN["details"](imported, result), int(entries[i][0])))
    return [c for _, _, c in entries], candidates


def engine(stack):
    cli = stack.enter_context(RUN["process"]([BINARY, "serve", "--stdio", "--pack", DATA / "game-pack.json"]))
    for locale in ("en", "zh-CN", "zh-TW"):
        cli("load_locale_pack", path=str(DATA / f"locale-{locale}.json"))
    return cli


def test_shard(tasks):
    builds, selected = [], {}
    with ExitStack() as stack:
        cli = engine(stack)
        project = None
        for source, row, payload in tasks:
            if source == "wegame":
                if project is None:
                    project = stack.enter_context(RUN["process"](["bun", HERE / "benchmark-wegame.ts"]))
                payload, _ = RUN["project_wegame"](cli, project, payload, cli("import_wegame", json=payload))
            xml, code, _, _ = RUN["shared_input"](payload)
            if sha256(xml.encode()).hexdigest() != row["xml_sha256"]:
                raise ValueError("Shared XML changed")
            doc = cli("import_build_code", code=code)
            cases, candidates = probe(cli, doc, xml, row)
            builds.append(dict(source=source, id=row["id"], xml_sha256=row["xml_sha256"], cases=cases))
            original = zlib.compress(xml.encode(), 1)
            for record, encoded, details, owner in candidates:
                # Select one certified representative per type, independent of the measured response.
                rank = (row["match"] != "matched", row["id"], record["instance"])
                # Unidentified lines have no stable identity. Keep every isolated diagnostic.
                key = source, record["key"] or "", () if record["key"] else rank
                if key not in selected or rank < selected[key][0]:
                    selected[key] = (rank, encoded, details, original, owner, len(record["lines"]))
    return builds, selected


def compare_response(before, after):
    """Report signed changes on the common observable surface. Neither engine is an oracle."""
    match = RUN["SCORING"]["match"]
    if (match(before) != "matched" or match(after) != "matched"
            or match({"pobr": before["pobr"], "pob2": after["pobr"]}) != "matched"):
        return dict(status="unaligned")
    compared, responses = 0, {}
    incompatible = {}
    for key in RUN["METRICS"]:
        if key == "combined_dps" and any(r["pob2"].get("combined_unit") == "average_damage"
                                         for r in (before, after)):
            incompatible[key] = "average_damage"
            continue
        readings = [r[engine] for engine in ("pobr", "pob2") for r in (before, after)]
        if any(key in r.get("unavailable", {}) or not RUN["SCORING"]["numeric"](r["metrics"].get(key))
               for r in readings):
            continue
        compared += 1
        a, b, c, d = (r["metrics"][key] for r in readings)
        x, y = b - a, d - c
        if math.isclose(a, b, abs_tol=1e-8) and math.isclose(c, d, abs_tol=1e-8):
            continue
        if math.isclose(x, y, abs_tol=1e-8, rel_tol=1e-6):
            relation = "close"
        elif math.isclose(a, b, abs_tol=1e-8):
            relation = "pob2_only"
        elif math.isclose(c, d, abs_tol=1e-8):
            relation = "pobr_only"
        else:
            relation = "same_direction" if x * y > 0 else "opposite"
        responses[key] = dict(pobr=x, pob2=y, relation=relation)
    status = "changed" if responses else "unchanged" if compared else "unavailable"
    return dict(status=status, compared=compared, responses=responses, incompatible_units=incompatible)


def peer_shard(task):
    lua, checkout, entries = task
    results = []
    with RUN["process"]([lua, HERE / "benchmark-pob2.lua"], cwd=checkout / "src", lua=True) as pb:
        loaded = None
        for (source, key, _), (rank, encoded, measured, original, owner, removed), before in entries:
            try:
                if loaded != rank[1]:
                    loaded = None
                    pb("load", xml=zlib.decompress(original).decode(), reference=True)
                    loaded = rank[1]
                check = pb("load", xml=zlib.decompress(encoded).decode(), owner=owner, removed=removed)["roll_check"]
                if check == "verified":
                    comparison = compare_response(before, dict(pobr=measured, pob2=pb("recalc")))
                else:
                    comparison = dict(status="not_isolated")
                comparison["roll_check"] = check
            except RUN["Failed"]:
                comparison = dict(status="failed")
            results.append(dict(source=source, key=key or None, id=rank[1],
                                instance=rank[2], **comparison))
    return results


def summarize(builds, peers):
    all_cases = [case for build in builds for case in build["cases"]]
    identified = [c for c in all_cases if c["key"]]
    tested = [c for c in identified if not c.get("failure") and c["mode"] != "coupled"]
    isolated = [c for c in tested if c["xml"]]
    changed = [c for c in isolated if c["delta"]]
    summary = dict(builds=len(builds), occurrences=len(all_cases), failures=sum("failure" in c for c in all_cases),
                   unidentified=len(all_cases) - len(identified), modes=Counter(c["mode"] for c in all_cases),
                   diagnostics_isolated=sum(c["mode"] == "diagnostic" and c["xml"] and "failure" not in c
                                            for c in all_cases),
                   peer_status=Counter(p["status"] for p in peers if p["key"]),
                   diagnostic_peer_status=Counter(p["status"] for p in peers if not p["key"]),
                   roll_checks=Counter(p["roll_check"] for p in peers if "roll_check" in p),
                   incompatible_units=Counter(k for p in peers for k in p.get("incompatible_units", {})),
                   peer_cells=Counter(r["relation"] for p in peers if p["key"] for r in p.get("responses", {}).values()))
    for name, group in (("identified", identified), ("tested", tested), ("isolated", isolated), ("changed", changed)):
        summary[name] = dict(types=len({c["key"] for c in group}), occurrences=len(group))
    return summary


def tasks(args, report):
    snapshot = FIX["snapshot"](args.archives)
    if (report["schema"] != 3 or report["limit"]
            or sha256(FIX["canonical"](snapshot)).hexdigest() != report["snapshot_sha256"]):
        raise ValueError("Require the exact full-run snapshot, in archive order")
    if RUN["digest"](BINARY) != report["binary_sha256"] or json.loads(
            (HERE.parent / "pipeline/data.lock.json").read_bytes()) != report["data"]:
        raise ValueError("CLI or data lock changed. Rerun the benchmark first.")
    seen = set()
    for path, dataset in zip(args.archives, report["datasets"], strict=True):
        for (source, info, payload, _, _), row in zip(RUN["dataset"](path, seen), dataset["rows"], strict=True):
            if (source != dataset["source"] or info["id"] != row["id"] or "support" not in row
                    or row.get("failed") or any(row[engine].get("unstable") for engine in ("pobr", "pob2"))):
                raise ValueError("Require stable paired rows with source traces")
            if not args.limit or row["number"] <= args.limit:
                yield source, row, payload
        if RUN["digest"](path) != dataset["sha256"]:
            raise ValueError("Archive changed during replay")


def run(args):
    files = RUN["harness"]()
    raw = args.report.read_bytes()
    report = json.loads(raw)
    bridge_files = [k for k in files if k in ("benchmark-wegame.ts", "benchmark_support.py")
                    or k.startswith("web/src/engine/")]
    if any(files[name] != report["harness"].get(name) for name in bridge_files):
        raise ValueError("The projection or inventory code changed. Regenerate the reference report.")
    pending = list(tasks(args, report))
    if args.pob2:
        lua = shutil.which(args.luajit)
        if (not lua or RUN["digest"](Path(lua)) != report["lua_sha256"]
                or RUN["git"](args.pob2, "status", "--porcelain")
                or RUN["git"](args.pob2, "rev-parse", "HEAD") != report["pob2"]
                or RUN["digest"](HERE / "benchmark-pob2.lua") != report["harness"]["benchmark-pob2.lua"]):
            raise ValueError("Expected the same clean PoB2 checkout, adapter and LuaJIT")
    builds, selected, peers = [], {}, []
    jobs = min(args.jobs, len(pending))
    with ProcessPoolExecutor(max_workers=jobs) as pool:
        for rows, candidates in pool.map(test_shard, [pending[i::jobs] for i in range(jobs)]):
            builds.extend(rows)
            for key, candidate in candidates.items():
                if key not in selected or candidate[0] < selected[key][0]:
                    selected[key] = candidate
            print("Checked", len(builds), "builds", flush=True)
        if args.pob2:
            index = {row["id"]: row for _, row, _ in pending}
            reps = [(k, v, index[v[0][1]]) for k, v in sorted(selected.items())]
            print("Paired XML variants", len(reps), flush=True)
            # Keep each original next to its variants so a worker only loads it once.
            reps.sort(key=lambda r: r[1][0][1])
            size = max(1, math.ceil(len(reps) / jobs))
            chunks = [(lua, args.pob2, reps[i:i+size]) for i in range(0, len(reps), size)]
            for group in pool.map(peer_shard, chunks):
                peers.extend(group)
                print("Compared", len(peers), "variants", flush=True)
    builds.sort(key=lambda b: (b["source"], b["id"]))
    peers.sort(key=lambda p: (p["source"], p["key"] or "", p["id"], p["instance"]))
    sources = {s: summarize([b for b in builds if b["source"] == s], [p for p in peers if p["source"] == s])
               for s in sorted({b["source"] for b in builds})}
    RUN["verify_runner"](files, report["binary_sha256"])
    return dict(schema=1, evidence="affix_ablation", report_sha256=sha256(raw).hexdigest(),
                snapshot_sha256=report["snapshot_sha256"], binary_sha256=report["binary_sha256"],
                data=report["data"], pob2=report["pob2"] if args.pob2 else None,
                harness=files,
                limit=args.limit, metrics=METRICS, sources=sources,
                summary=summarize(builds, peers), builds=builds, peers=peers)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archives", type=Path, nargs="+")
    parser.add_argument("--report", type=Path, required=True, help="complete benchmark.py report for these inputs")
    parser.add_argument("--out", type=Path, required=True, help="new private report outside the checkout")
    parser.add_argument("--pob2", type=Path, help="also replay one isolated XML edit per source and type")
    parser.add_argument("--luajit", default=os.environ.get("LUAJIT", "luajit"))
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--limit", type=int, help="smoke test only, first N builds per archive")
    args = parser.parse_args()
    if not 1 <= args.jobs <= 16 or args.limit is not None and args.limit < 1:
        parser.error("Use 1-16 workers and a positive smoke limit")
    FIX["output_path"](args.out)
    result = run(args)
    FIX["write_report"](args.out, result)
    print(json.dumps(result["summary"]))
    return int(bool(result["summary"]["failures"] or any(p["status"] == "failed" for p in result["peers"])))


if __name__ == "__main__":
    sys.exit(main())
