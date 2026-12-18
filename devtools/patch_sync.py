#!/usr/bin/env python3
"""Candidate single-command patch sync (`mise run patch:sync`).

Resolves and verifies per-patch owner inputs (`facts` and `locale`) plus the
fixed immutable `compat_seed`, compiles a candidate runtime snapshot, 3-block
Web pack and `configGameRelevance.json` via `pobr-pack build` into a fresh
`.cache/` directory, writes a candidate `pobr-data-lock/v3` lock, a layered
`build-receipt.json`, and a domain-grouped diff report, without touching the
active production lock (`pipeline/data.lock.json`) or active `data/`.
"""

import argparse
from datetime import UTC, datetime
from difflib import unified_diff
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import uuid

from . import ROOT, diff_data
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from pipeline.imports.data_imports import encoded, regular, require, sha, write
from pipeline.runtime import data_bundle as bundle
from pipeline.runtime import runtime_pack
from pipeline.runtime import v3_lock


RECEIPT_SCHEMA = "pobr-patch-sync-receipt/v1"
DIFF_REPORT_SCHEMA = "pobr-patch-sync-diff/v1"
COVERAGE_REPORT_FORMAT = "pobr-adapter-coverage/v1"

# Additional base domains beyond diff_data.DOMAINS for richer root-cause grouping.
EXTRA_SEMANTIC_DOMAINS = {
    "granted_effects": ("base/granted_effects.json", "list", None, "id",
                        ["name", "cast_time", "active_skill", "support_gem", "stat_set_ids"]),
    "skill_gems": ("base/skill_gems.json", "list", None, "id",
                   ["name", "gem_type", "granted_effect_id", "stat_requirements", "tags"]),
    "stats": ("base/stats.json", "list", None, "id",
              ["is_local", "is_virtual", "min", "max"]),
}


def is_local_input(value):
    if value.startswith(("/", "./", "../")) or value.endswith(".zip"):
        return True
    candidate = Path(value)
    return candidate.exists() or candidate.is_symlink()


def default_out_dir(root, patch):
    stamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ-") + uuid.uuid4().hex[:8]
    return Path(root) / ".cache/patch-sync" / f"{patch}-{stamp}"


def resolve_pobr_pack(root, requested):
    path = v3_lock.safe_path(requested if requested is not None else Path(root) / "target/release/pobr-pack")
    require(path.is_file(), f"pobr-pack binary not found: {path} (pass --pobr-pack)")
    require(os.access(path, os.X_OK), f"pobr-pack binary is not executable: {path}")
    return path


def _json_without_meta(raw):
    try:
        doc = bundle.decode(raw)
    except (ValueError, UnicodeDecodeError):
        return None
    if isinstance(doc, dict) and "_meta" in doc:
        return {k: v for k, v in doc.items() if k != "_meta"}
    return doc


def _classify_domain(rel_path):
    parts = Path(rel_path).parts
    if rel_path == "manifest.json":
        return "manifest", "manifest"
    if len(parts) >= 2 and parts[0] == "overlay-common":
        return "overlay-common", Path(parts[-1]).stem
    if len(parts) >= 3 and parts[0] == "i18n":
        return f"i18n/{parts[1]}", Path(parts[-1]).stem
    if len(parts) >= 2 and parts[0] in ("base", "overlay", "generated"):
        return parts[0], Path(parts[-1]).stem
    return "other", Path(rel_path).stem


def _collect_snapshot_map(data_dir, version):
    """Collect relative path -> raw bytes for `<data_dir>/<version>` and optional `overlay-common`."""
    data_dir = v3_lock.safe_path(data_dir)
    patch_dir = data_dir / version
    require(patch_dir.is_dir(), f"Snapshot patch directory not found: {patch_dir}")
    files = {}
    for item in sorted(patch_dir.rglob("*.json")):
        v3_lock.safe_path(item)
        rel = item.relative_to(patch_dir).as_posix()
        files[rel] = regular(item)
    common_dir = data_dir / "overlay-common"
    if common_dir.is_dir():
        for item in sorted(common_dir.rglob("*.json")):
            v3_lock.safe_path(item)
            rel = "overlay-common/" + item.relative_to(common_dir).as_posix()
            files[rel] = regular(item)
    return files


def resolve_baseline_snapshot(baseline_path):
    """Resolve `--baseline-data` (either a data root with CURRENT or a direct patch dir)."""
    base = v3_lock.safe_path(baseline_path)
    require(base.is_dir(), f"Baseline data directory not found: {base}")
    current_file = base / "CURRENT"
    if current_file.is_file():
        version = regular(current_file).decode("utf-8").strip()
        require(bool(v3_lock.PATCH_RE.fullmatch(version)),
                f"Invalid baseline CURRENT version: {version!r}")
        patch_dir = base / version
        require(patch_dir.is_dir(), f"Baseline patch directory missing: {patch_dir}")
        return base, version, patch_dir
    if (base / "manifest.json").is_file():
        manifest = bundle.decode(regular(base / "manifest.json"))
        version = manifest.get("poe_version")
        require(isinstance(version, str) and bool(v3_lock.PATCH_RE.fullmatch(version)),
                f"Baseline manifest missing valid poe_version: {base / 'manifest.json'}")
        return base.parent, version, base
    raise ValueError(f"Baseline path must be a data root (with CURRENT) or patch directory (with manifest.json): {base}")


def _semantic_diff_domains(old_patch_dir, new_patch_dir, sample_limit=15):
    domains = {**diff_data.DOMAINS, **EXTRA_SEMANTIC_DOMAINS}
    results = {}
    total_changes = 0
    for dom, (rel, mode, container, key_field, fields) in sorted(domains.items()):
        op = Path(old_patch_dir) / rel
        np = Path(new_patch_dir) / rel
        if not op.is_file() or not np.is_file():
            continue
        old_obj = diff_data.extract(diff_data.load(op), mode, container, key_field)
        new_obj = diff_data.extract(diff_data.load(np), mode, container, key_field)
        if old_obj is None or new_obj is None:
            continue
        added, removed, changed = diff_data.keyed_diff(old_obj, new_obj, fields)
        count = len(added) + len(removed) + len(changed)
        total_changes += count
        if count > 0:
            results[dom] = {
                "file": rel,
                "old_count": len(old_obj),
                "new_count": len(new_obj),
                "added_count": len(added),
                "removed_count": len(removed),
                "changed_count": len(changed),
                "added_sample": added[:sample_limit],
                "removed_sample": removed[:sample_limit],
                "changed_sample": [
                    {"key": k, "fields": fs} for k, fs in changed[:sample_limit]
                ],
            }
    return results, total_changes


def build_diff_report(candidate_data_dir, patch, candidate_outputs, input_summary,
                      *, baseline_data=None, baseline_config_relevance=None,
                      candidate_config_relevance=None, verifications=None,
                      coverage_issues=None):
    """Build structured JSON and Markdown diff reports grouped by domain/root-cause."""
    verifications = verifications or {}
    report = {
        "schema": DIFF_REPORT_SCHEMA,
        "patch": patch,
        "inputs": input_summary,
        "outputs": candidate_outputs,
        "verifications": verifications,
        "coverage_issues": coverage_issues,
        "baseline": None,
        "classification": "no_baseline",
        "snapshot_byte_identical": None,
        "l2_zero_diff": None,
        "file_summary": None,
        "domain_groups": {},
        "semantic_diffs": {},
        "config_relevance_diff": None,
    }
    report["l2_zero_diff"] = verifications.get("l2", {}).get("l2_zero_diff")

    if baseline_data is not None:
        base_root, base_ver, base_patch_dir = resolve_baseline_snapshot(baseline_data)
        cand_patch_dir = Path(candidate_data_dir) / patch
        base_files = _collect_snapshot_map(base_root, base_ver)
        cand_files = _collect_snapshot_map(candidate_data_dir, patch)

        base_manifest_raw = regular(base_patch_dir / "manifest.json")
        cand_manifest_raw = regular(cand_patch_dir / "manifest.json")
        base_manifest_doc = bundle.decode(base_manifest_raw)
        cand_manifest_doc = bundle.decode(cand_manifest_raw)
        _, base_runtime_id = bundle.data_inputs(base_root, base_ver)
        report["baseline"] = {
            "data_root": str(base_root),
            "version": base_ver,
            "full_snapshot_manifest": {"bytes": len(base_manifest_raw), "sha256": sha(base_manifest_raw)},
            "full_snapshot_runtime_identity": base_runtime_id,
        }

        manifest_structural_diff = {}
        for key in ("schema_version", "poe_version", "contract_version", "domains", "languages"):
            if base_manifest_doc.get(key) != cand_manifest_doc.get(key):
                manifest_structural_diff[key] = {
                    "before": base_manifest_doc.get(key),
                    "after": cand_manifest_doc.get(key),
                }
        report["manifest_structural_diff"] = manifest_structural_diff

        added = sorted(set(cand_files) - set(base_files))
        removed = sorted(set(base_files) - set(cand_files))
        common = sorted(set(cand_files) & set(base_files))
        changed = []
        content_changed = []
        metadata_only_changed = []

        groups = {}

        def record_group(rel, status, old_raw, new_raw, semantic_equal=False):
            layer, domain = _classify_domain(rel)
            entry = groups.setdefault(layer, {
                "added": [],
                "removed": [],
                "changed": [],
                "metadata_only_changed": [],
            })
            item = {
                "file": rel,
                "domain": domain,
                "old_bytes": None if old_raw is None else len(old_raw),
                "new_bytes": None if new_raw is None else len(new_raw),
                "old_sha256": None if old_raw is None else sha(old_raw),
                "new_sha256": None if new_raw is None else sha(new_raw),
            }
            if status == "added":
                entry["added"].append(item)
            elif status == "removed":
                entry["removed"].append(item)
            elif semantic_equal:
                entry["metadata_only_changed"].append(item)
            else:
                entry["changed"].append(item)

        for rel in added:
            record_group(rel, "added", None, cand_files[rel])
        for rel in removed:
            record_group(rel, "removed", base_files[rel], None)
        for rel in common:
            old_raw, new_raw = base_files[rel], cand_files[rel]
            if old_raw != new_raw:
                changed.append(rel)
                if rel != "manifest.json" and _json_without_meta(old_raw) == _json_without_meta(new_raw):
                    metadata_only_changed.append(rel)
                    record_group(rel, "changed", old_raw, new_raw, semantic_equal=True)
                else:
                    content_changed.append(rel)
                    record_group(rel, "changed", old_raw, new_raw, semantic_equal=False)

        semantic_diffs, semantic_total = _semantic_diff_domains(base_patch_dir, cand_patch_dir)
        report["domain_groups"] = {k: groups[k] for k in sorted(groups)}
        report["semantic_diffs"] = semantic_diffs

        config_diff = None
        if baseline_config_relevance is not None and candidate_config_relevance is not None:
            old_cfg_raw = regular(v3_lock.safe_path(baseline_config_relevance))
            new_cfg_raw = regular(v3_lock.safe_path(candidate_config_relevance))
            old_cfg = bundle.decode(old_cfg_raw)
            new_cfg = bundle.decode(new_cfg_raw)
            config_diff = {
                "baseline_path": str(v3_lock.safe_path(baseline_config_relevance)),
                "byte_identical": old_cfg_raw == new_cfg_raw,
                "semantic_identical": old_cfg == new_cfg,
                "old_sha256": sha(old_cfg_raw),
                "new_sha256": sha(new_cfg_raw),
            }
        report["config_relevance_diff"] = config_diff

        byte_identical = not added and not removed and not changed
        config_bytes_changed = config_diff is not None and not config_diff["byte_identical"]
        config_semantic_changed = config_diff is not None and not config_diff["semantic_identical"]
        non_manifest_content_changed = [f for f in content_changed if f != "manifest.json"]
        if byte_identical and not config_bytes_changed:
            classification = "snapshot_byte_identical"
        elif byte_identical and config_bytes_changed:
            classification = "config_relevance_changed"
        elif (not added and not removed and not non_manifest_content_changed
              and not manifest_structural_diff and semantic_total == 0
              and not config_semantic_changed):
            classification = "metadata_or_formatting_only"
        else:
            classification = "data_changed"

        report["snapshot_byte_identical"] = byte_identical
        report["classification"] = classification
        report["file_summary"] = {
            "baseline_files": len(base_files),
            "candidate_files": len(cand_files),
            "added": len(added),
            "removed": len(removed),
            "changed_bytes": len(changed),
            "changed_content": len(content_changed),
            "changed_metadata_or_formatting_only": len(metadata_only_changed),
            "semantic_domain_changes": semantic_total,
        }

    md = render_diff_markdown(report)
    return report, md


def render_diff_markdown(report):
    cov = report.get("coverage_issues")
    lines = [
        f"# Patch Sync Diff Report (`{report['patch']}`)",
        "",
        f"- **Classification**: `{report['classification']}`",
        f"- **Snapshot byte-identical**: `{report['snapshot_byte_identical']}`",
        f"- **L2 numeric zero-diff**: `{report['l2_zero_diff']}` (only true/false when `--verify-l2` ran)",
    ]
    if cov is not None:
        lines.append(f"- **Compiler coverage issues**: `{cov['total_issues']}` (mode=`{cov['mode']}`)")
    lines.extend([
        "",
        "## Verified Input Fingerprints",
        "",
        "| Input | Source | Bytes | SHA-256 |",
        "| --- | --- | ---: | --- |",
    ])
    for name in ("facts", "locale", "compat_seed"):
        item = report["inputs"][name]
        lines.append(f"| `{name}` | `{item['source']}` | {item['bytes']} | `{item['sha256']}` |")

    out = report["outputs"]
    lines.extend([
        "",
        "## Candidate Output Identities (Layered)",
        "",
        f"- **Full snapshot manifest**: `{out['full_snapshot']['manifest']['sha256']}` ({out['full_snapshot']['manifest']['bytes']} bytes)",
        f"- **Full snapshot `runtime_identity`**: `{out['full_snapshot']['runtime_identity']}` ({out['full_snapshot']['file_count']} files)",
        f"- **Compact Web pack (`{out['web_pack']['locale']}`) `runtime_identity`**: `{out['web_pack']['runtime_identity']}`",
        f"- **Compact Web pack `release_id`**: `{out['web_pack']['release_id']}`",
        f"- **`configGameRelevance.json`**: `{out['config_relevance']['sha256']}` ({out['config_relevance']['bytes']} bytes)",
        "",
    ])

    if report["baseline"] is None:
        lines.extend([
            "## Baseline Comparison",
            "",
            "No `--baseline-data` was provided; diff comparison was skipped.",
            "",
        ])
    else:
        base = report["baseline"]
        fs = report["file_summary"]
        lines.extend([
            "## Baseline Comparison",
            "",
            f"- **Baseline**: `{base['version']}` at `{base['data_root']}`",
            f"- **Baseline full snapshot manifest**: `{base['full_snapshot_manifest']['sha256']}`",
            f"- **Baseline full snapshot `runtime_identity`**: `{base['full_snapshot_runtime_identity']}`",
            f"- **JSON files** (`<patch>/*.json` + `overlay-common/*.json`): baseline={fs['baseline_files']}, candidate={fs['candidate_files']}, "
            f"added={fs['added']}, removed={fs['removed']}, changed_bytes={fs['changed_bytes']} "
            f"(content={fs['changed_content']}, metadata/formatting_only={fs['changed_metadata_or_formatting_only']}), "
            f"semantic_domain_changes={fs['semantic_domain_changes']}",
            "",
        ])
        if report["config_relevance_diff"] is not None:
            cfg = report["config_relevance_diff"]
            lines.append(
                f"- **Config relevance**: byte_identical=`{cfg['byte_identical']}`, "
                f"semantic_identical=`{cfg['semantic_identical']}` "
                f"(`{cfg['old_sha256'][:12]}` -> `{cfg['new_sha256'][:12]}`)"
            )
            lines.append("")

        if report["domain_groups"]:
            lines.extend(["### Grouped File Changes by Layer/Domain", ""])
            for layer, group in report["domain_groups"].items():
                lines.append(
                    f"- **`{layer}`**: +{len(group['added'])} added, -{len(group['removed'])} removed, "
                    f"~{len(group['changed'])} content changed, ~{len(group['metadata_only_changed'])} metadata/formatting only"
                )
                for item in group["added"][:20]:
                    lines.append(f"  - `+ {item['file']}` ({item['new_bytes']} B, `{item['new_sha256'][:12]}`)")
                for item in group["removed"][:20]:
                    lines.append(f"  - `- {item['file']}` ({item['old_bytes']} B, `{item['old_sha256'][:12]}`)")
                for item in group["changed"][:20]:
                    lines.append(
                        f"  - `~ {item['file']}` ({item['old_bytes']} -> {item['new_bytes']} B, "
                        f"`{item['old_sha256'][:12]}` -> `{item['new_sha256'][:12]}`)"
                    )
                for item in group["metadata_only_changed"][:10]:
                    lines.append(
                        f"  - `~ (meta/format) {item['file']}` ({item['old_bytes']} -> {item['new_bytes']} B)"
                    )
            lines.append("")

        if report["semantic_diffs"]:
            lines.extend(["### Semantic Keyed Diffs by Domain", ""])
            for dom, detail in report["semantic_diffs"].items():
                lines.append(
                    f"- **`{dom}`** (`{detail['file']}`): "
                    f"old={detail['old_count']} new={detail['new_count']} "
                    f"(+{detail['added_count']} -{detail['removed_count']} ~{detail['changed_count']})"
                )
                for key in detail["added_sample"][:10]:
                    lines.append(f"  - `+ {key}`")
                for key in detail["removed_sample"][:10]:
                    lines.append(f"  - `- {key}`")
                for row in detail["changed_sample"][:10]:
                    fields = ", ".join(row["fields"]) if row["fields"] else "value"
                    lines.append(f"  - `~ {row['key']}` ({fields})")
            lines.append("")

    if report["verifications"]:
        lines.extend(["## Verifications", ""])
        for name, detail in report["verifications"].items():
            status = "PASS" if detail.get("passed") else ("SKIPPED" if not detail.get("ran", True) else "FAIL")
            extra = ""
            if name == "display_audit" and detail.get("ran") and "builds_audited" in detail:
                raw_summary = ", ".join(f"{lang}={cnt}" for lang, cnt in sorted(detail.get("raw_id_counts", {}).items()))
                extra = f" ({detail['builds_audited']} builds, strict_problems={detail.get('strict_problem_count')}, raw_ids: {raw_summary})"
            elif name == "l2" and detail.get("ran") and "changed_stats" in detail:
                extra = f" (changed_builds={detail.get('changed_builds')}, changed_stats={detail.get('changed_stats')})"
            lines.append(f"- **`{name}`**: {status}{extra}")
        lines.append("")

    if cov and cov.get("total_issues", 0) > 0:
        domain_summary = ", ".join(f"`{dom}`={cnt}" for dom, cnt in sorted(cov.get("by_domain", {}).items()))
        action_summary = ", ".join(
            f"`{act}`={cnt}" for act, cnt in sorted(cov.get("counts", {}).items()) if cnt > 0
        )
        lines.extend([
            "## Compiler Forward Coverage Issues",
            "",
            f"- **Total issues**: `{cov['total_issues']}` (by domain: {domain_summary})",
        ])
        if action_summary:
            lines.append(f"- **By action**: {action_summary}")
        lines.append("")
        issues = cov.get("issues", [])
        for issue in issues[:50]:
            lines.append(
                f"- `[{issue['domain']}]` `{issue['action']}` `{issue['kind']}` "
                f"(`{issue['entity']}`): {issue['message']}"
            )
        if len(issues) > 50:
            lines.append(f"- `...` and {len(issues) - 50} more issues in `coverage-report.json`")
        lines.append("")

    return "\n".join(lines)


def read_coverage_report(path, *, strict):
    """Validate and normalize the structured coverage JSON emitted by `pobr-pack build`."""
    path = v3_lock.safe_path(path)
    require(path.is_file(), f"pobr-pack build did not emit coverage report: {path}")
    doc = bundle.decode(regular(path))
    require(isinstance(doc, dict) and doc.get("format") == COVERAGE_REPORT_FORMAT,
            f"Unexpected coverage report format in {path}")
    expected_mode = "strict" if strict else "forward"
    require(doc.get("mode") == expected_mode,
            f"Coverage report mode mismatch: expected {expected_mode!r}, got {doc.get('mode')!r}")
    total = doc.get("total_issues")
    require(type(total) is int and total >= 0, "Invalid coverage report total_issues")
    by_domain = doc.get("by_domain")
    require(isinstance(by_domain, dict)
            and all(isinstance(k, str) and bool(k) and type(v) is int and v > 0 for k, v in by_domain.items()),
            "Invalid coverage report by_domain counts")
    counts = doc.get("counts")
    require(isinstance(counts, dict)
            and all(isinstance(k, str) and bool(k) and type(v) is int and v >= 0 for k, v in counts.items()),
            "Invalid coverage report action counts")
    issues = doc.get("issues")
    require(isinstance(issues, list) and len(issues) == total,
            "Coverage report issues length differs from total_issues")
    require(sum(by_domain.values()) == total,
            "Coverage report by_domain sum differs from total_issues")
    require(sum(counts.values()) == total,
            "Coverage report action counts sum differs from total_issues")
    actual_domains = {}
    for issue in issues:
        require(
            isinstance(issue, dict)
            and all(isinstance(issue.get(field), str) and bool(issue[field])
                    for field in ("domain", "kind", "entity", "action", "message")),
            f"Invalid coverage report issue entry: {issue!r}",
        )
        actual_domains[issue["domain"]] = actual_domains.get(issue["domain"], 0) + 1
    require(actual_domains == by_domain,
            "Coverage report by_domain counts differ from issue entries")
    if strict:
        require(total == 0, f"Strict pobr-pack build reported {total} coverage issues")
    return {
        "format": doc["format"],
        "mode": doc["mode"],
        "report_json": str(path),
        "total_issues": total,
        "by_domain": dict(sorted(by_domain.items())),
        "counts": dict(sorted(counts.items())),
        "issues": issues,
    }


STRICT_DISPLAY_RE = re.compile(
    r"(?:error|exception|unresolved$|non-finite|<= 0|missing item|"
    r" is (?:metadata id|skill id|CamelCase id|snake_case key|placeholder|leaked value|empty)| shows )"
)


DISPLAY_LANGUAGES = ("en-US", "zh-CN", "zh-TW")


def display_codes(root, inputs):
    if inputs is None:
        snapshot = bundle.decode(regular(root / "examples/output-snapshot.json"))
        registered = snapshot["builds"]
        require(isinstance(registered, dict) and registered, "Missing registered display builds")
        corpora = set()
        for name in registered:
            folder = root / bundle.relative_path(name)
            require(v3_lock.safe_path(folder / "code.txt").is_file(), f"Registered build is missing: {name}/code.txt")
            corpora.add(folder.parent)
        inputs = sorted(corpora)
    files = set()
    for value in inputs:
        path = v3_lock.safe_path(root / value)
        if path.is_file():
            found = [path]
        else:
            directory = path / "builds" if (path / "builds").is_dir() else path
            direct = directory / "code.txt"
            found = [direct] if direct.is_file() else sorted(directory.glob("*/code.txt"))
        require(found, f"No build codes at {path}")
        files.update(v3_lock.safe_path(item) for item in found)
    require(files, "No display builds selected")
    return sorted(map(str, files))


def run_display_verification(root, candidate_data_dir, patch, out_dir, build_paths=None, runner=subprocess.run):
    targets = display_codes(Path(root), build_paths)
    audit_json = Path(out_dir) / "display-audit.json"
    audit_log = Path(out_dir) / "display-audit.log"
    env = {
        **os.environ,
        "POBR_DATA_ROOT": str(candidate_data_dir),
        "POBR_DATA_VERSION": patch,
    }
    cmd = [
        "node",
        str(Path(root) / "web/scripts/display-audit.mjs"),
        "--strict",
        "--data-root", str(candidate_data_dir),
        "--json", str(audit_json),
        "--langs", ",".join(DISPLAY_LANGUAGES),
        *targets,
    ]
    proc = runner(cmd, cwd=root, env=env, capture_output=True, text=True, check=False)
    audit_log.write_text((proc.stdout or "") + (proc.stderr or ""), encoding="utf-8")
    summary = {
        "ran": True,
        "passed": False,
        "exit_code": proc.returncode,
        "data_root": str(candidate_data_dir),
        "report_json": str(audit_json) if audit_json.is_file() else None,
        "log": str(audit_log),
    }
    if not audit_json.is_file():
        summary["error"] = "display audit did not emit its JSON report"
        return summary
    try:
        doc = bundle.decode(regular(audit_json))
    except (OSError, ValueError) as error:
        summary["error"] = f"invalid display audit report: {error}"
        return summary
    if not isinstance(doc, dict) or doc.get("dataRoot") != str(candidate_data_dir) or doc.get("data") != patch:
        summary["error"] = "Display audit did not load the expected candidate data root and patch"
        return summary
    catalogs = doc.get("catalogRaw")
    if (doc.get("missingLanguages") != [] or not isinstance(catalogs, dict)
            or set(catalogs) != set(DISPLAY_LANGUAGES) or not all(isinstance(ids, list) for ids in catalogs.values())):
        summary["error"] = f"Display audit did not cover all required languages: {doc.get('missingLanguages')}"
        return summary
    build_results = doc.get("results")
    if (not isinstance(build_results, list) or not all(isinstance(row, dict)
            and isinstance(row.get("input"), str) and isinstance(row.get("problems"), list)
            and all(isinstance(problem, dict) for problem in row["problems"])
            for row in build_results) or sorted(row["input"] for row in build_results) != targets):
        summary["error"] = "Display audit build inventory differs from the requested corpus"
        return summary
    raw_counts = {lang: len(ids) for lang, ids in catalogs.items()}
    error_problems = sum(
        1
        for build in build_results
        for problem in build.get("problems", [])
        if (problem["strict"] if isinstance(problem.get("strict"), bool)
            else STRICT_DISPLAY_RE.search(str(problem.get("kind", ""))))
    )
    summary.update({
        "source": doc.get("source"),
        "data_version": doc.get("data"),
        "builds_audited": len(build_results),
        "raw_id_counts": raw_counts,
        "strict_problem_count": error_problems,
    })
    summary["passed"] = (
        proc.returncode == 0
        and len(build_results) > 0
        and error_problems == 0
        and all(count == 0 for count in raw_counts.values())
    )
    return summary


L2_NUMBER = re.compile(r"-?[0-9]+\.[0-9]{6}|-?Infinity")


def valid_l2_difference(row):
    if not isinstance(row, dict) or not isinstance(row.get("build"), str) or not row["build"]:
        return False
    stats = row.get("stats")
    return (isinstance(stats, list) and len(stats) == 1 and isinstance(stats[0], str) and bool(stats[0])
            and all(key in row and (row[key] is None or
                    isinstance(row[key], str) and L2_NUMBER.fullmatch(row[key])) for key in ("before", "after"))
            and row["before"] != row["after"])


def run_l2_verification(root, candidate_data_dir, patch, full_snapshot_runtime_identity,
                        out_dir, *, baseline_patch_dir=None, runner=subprocess.run):
    l2_report = Path(out_dir) / "l2-report.json"
    l2_log = Path(out_dir) / "l2-verify.log"
    snapshot_path = Path(root) / "examples/output-snapshot.json"
    snapshot_raw = regular(snapshot_path)
    expected = bundle.decode(snapshot_raw)
    baseline_pin = {"bytes": len(snapshot_raw), "sha256": sha(snapshot_raw)}
    with tempfile.TemporaryDirectory(prefix=".l2-lock-", dir=Path(out_dir)) as temp:
        lock_file = Path(temp) / "snapshot-lock.json"
        write(lock_file, encoded({"runtime_identity": full_snapshot_runtime_identity}))
        env = {
            **{key: value for key, value in os.environ.items() if not key.startswith("POBR_")},
            "POBR_OUTPUT_SNAPSHOT": str(snapshot_path),
            "POBR_DATA_ROOT": str(candidate_data_dir),
            "POBR_DATA_VERSION": patch,
            "POBR_SNAPSHOT_MODE": "report",
            "POBR_SNAPSHOT_LOCK": str(lock_file),
            "POBR_SNAPSHOT_REPORT": str(l2_report),
            "CARGO_TARGET_DIR": str(Path(root) / "target"),
            "CARGO_BUILD_RUSTC_WRAPPER": "",
            "CARGO_NET_OFFLINE": "true",
        }
        if baseline_patch_dir is not None:
            env["POBR_SNAPSHOT_BASELINE_DATA"] = str(baseline_patch_dir)
        cmd = [
            "cargo", "run", "--locked", "-q", "-p", "pobr-parity", "--",
            "snapshot", "report",
        ]
        proc = runner(cmd, cwd=root, env=env, capture_output=True, text=True, check=False)
    l2_log.write_text((proc.stdout or "") + (proc.stderr or ""), encoding="utf-8")
    summary = {
        "ran": True,
        "passed": False,
        "exit_code": proc.returncode,
        "data_root": str(candidate_data_dir),
        "baseline_snapshot": baseline_pin,
        "report_json": str(l2_report) if l2_report.is_file() else None,
        "log": str(l2_log),
        "report_valid": False,
        "l2_zero_diff": None,
    }
    if regular(snapshot_path) != snapshot_raw:
        summary["error"] = "Tracked examples/output-snapshot.json changed during L2 check"
        return summary
    if not l2_report.is_file():
        summary["error"] = "L2 check did not emit l2-report.json"
        return summary
    try:
        doc = bundle.decode(regular(l2_report))
    except (OSError, ValueError) as error:
        summary["error"] = f"invalid L2 report JSON: {error}"
        return summary
    if not isinstance(doc, dict) or doc.get("schema") != "pobr-output-diff/v1":
        summary["error"] = "unexpected L2 report schema"
        return summary
    if doc.get("before") != {key: expected[key] for key in ("runtime_identity", "engine_version")}:
        summary["error"] = "L2 report does not match the tracked baseline"
        return summary
    after = doc.get("after")
    if not isinstance(after, dict) or after.get("runtime_identity") != full_snapshot_runtime_identity:
        summary["error"] = (
            f"L2 report after.runtime_identity mismatch: "
            f"expected {full_snapshot_runtime_identity!r}, got {after.get('runtime_identity') if isinstance(after, dict) else None!r}"
        )
        return summary
    diffs = doc.get("differences")
    if not isinstance(diffs, list) or not all(map(valid_l2_difference, diffs)):
        summary["error"] = "Invalid L2 difference rows"
        return summary
    changed_builds = {row["build"] for row in diffs}
    summary.update({
        "report_valid": proc.returncode == 0,
        "after_runtime_identity": after["runtime_identity"],
        "changed_builds": len(changed_builds),
        "changed_stats": len(diffs),
        "l2_zero_diff": len(diffs) == 0 if proc.returncode == 0 else None,
        "root_causes": doc.get("root_causes"),
        "passed": proc.returncode == 0,
    })
    return summary


REVIEW_LOCK = "pipeline/data.lock.v3.json"


def prepare_pr_files(root, out, document, receipt):
    """Produce a one-file Git patch and PR body; never stage, commit, or publish."""
    v3_lock.validate(document)
    target = root / REVIEW_LOCK
    v3_lock.safe_path(target)
    old = regular(target) if target.exists() else None
    if old is not None:
        v3_lock.validate(bundle.decode(old))
        require(old.endswith(b"\n"), f"{REVIEW_LOCK} must end with a newline")
    new = encoded(document)
    patch_path = None
    if old != new:
        header = f"diff --git a/{REVIEW_LOCK} b/{REVIEW_LOCK}\n"
        if old is None:
            header += "new file mode 100644\n"
        patch = unified_diff((old or b"").decode().splitlines(keepends=True), new.decode().splitlines(keepends=True),
                             fromfile=f"a/{REVIEW_LOCK}" if old is not None else "/dev/null", tofile=f"b/{REVIEW_LOCK}")
        patch_path = out / "data-lock.patch"
        write(patch_path, (header + "".join(patch)).encode())
    checks = receipt["verifications"]
    l2 = checks["l2"]
    display = checks["display_audit"]
    if not receipt["passed"] or l2.get("l2_zero_diff") is False:
        status = "REVIEW_REQUIRED"
    elif display.get("passed") is True and l2.get("l2_zero_diff") is True and receipt["strict_pack"]:
        status = "ZERO_L2_DIFF"
    else:
        status = "VALIDATION_PENDING"
    cov = receipt.get("coverage_issues") or {}
    cov_total = cov.get("total_issues", 0)
    cov_note = "passed" if receipt["strict_pack"] else (
        f"not run ({cov_total} forward coverage issues)" if cov_total else "not run"
    )
    lines = [
        f"# Review PoE 2 data for {document['target']['game_patch']}", "",
        f"Status: **{status}**. This patch changes only `{REVIEW_LOCK}`; it does not activate or deploy it.", "",
        "| Owner | Release | Archive SHA-256 |", "| --- | --- | --- |",
        *(f"| `{name}` | `{entry['repository']}@{entry['tag']}` | `{entry['sha256']}` |"
          for name, entry in document["inputs"].items()),
        "", f"- Candidate lock SHA-256: `{sha(new)}`",
        f"- Snapshot manifest SHA-256: `{receipt['outputs']['full_snapshot']['manifest']['sha256']}`",
        f"- Web release ID: `{receipt['outputs']['web_pack']['release_id']}`",
        f"- Strict compiler coverage: {cov_note}",
        f"- Strict display: {'passed' if display.get('passed') is True else 'failed' if display['ran'] else 'not run'}",
        f"- L2 report: {'valid' if l2.get('report_valid') else 'invalid' if l2['ran'] else 'not run'}; "
        f"changed stats: {l2.get('changed_stats', 'unknown')}", "",
        "Review any changed L2 rows before updating the tracked snapshot. The candidate check rebuilds the exact proposed lock; `pipeline/data.lock.json` is only updated after review via `mise run data:adopt`.", "",
    ]
    body = out / "pr-body.md"
    write(body, "\n".join(lines).encode())
    return {"status": status, "changed": patch_path is not None,
            "patch": str(patch_path) if patch_path is not None else None, "body": str(body)}


RESERVED_OUT_CHILDREN = frozenset({
    "data-lock.patch", "pr-body.md",
    "data",
    "web-pack",
    "configGameRelevance.json",
    "coverage-report.json",
    "build-receipt.json",
    "diff-report.json",
    "diff-report.md",
    "pack.log",
    "display-audit.json",
    "display-audit.log",
    "l2-report.json",
    "l2-verify.log",
})


def _check_non_overlapping_outputs(out_dir, lock_path, cache_dir):
    require(lock_path != out_dir and not out_dir.is_relative_to(lock_path),
            f"--lock-out overlaps --out directory: {lock_path}")
    for name in RESERVED_OUT_CHILDREN:
        reserved = out_dir / name
        require(lock_path != reserved and not lock_path.is_relative_to(reserved),
                f"--lock-out cannot write into reserved output path {reserved}: {lock_path}")
    require(cache_dir != out_dir and not cache_dir.is_relative_to(out_dir)
            and not out_dir.is_relative_to(cache_dir),
            f"--cache and --out directories cannot overlap: {cache_dir} vs {out_dir}")
    require(lock_path != cache_dir and not lock_path.is_relative_to(cache_dir)
            and not cache_dir.is_relative_to(lock_path),
            f"--lock-out and --cache cannot overlap: {lock_path} vs {cache_dir}")


def sync_patch(
    *,
    root=ROOT,
    patch=None,
    facts=None,
    locale=None,
    lock=None,
    prepare_pr=False,
    facts_sha256=None,
    facts_bytes=None,
    facts_asset=None,
    facts_repo=None,
    locale_sha256=None,
    locale_bytes=None,
    locale_asset=None,
    locale_repo=None,
    compat_seed=None,
    compat_seed_repo=None,
    realm="international",
    web_locale="zh-CN",
    out=None,
    lock_out=None,
    trusted_lock=None,
    cache=None,
    pobr_pack=None,
    rules=None,
    owned_config_options=None,
    baseline_data=None,
    baseline_config_relevance=None,
    formal=False,
    fetch=False,
    offline=None,
    strict=False,
    verify_display=False,
    display_builds=None,
    verify_l2=False,
    require_zero_l2=False,
    release_fetcher=None,
    release_pages=v3_lock.github_release_page,
    git_fetcher=None,
    release_base=None,
    runner=subprocess.run,
):
    root = v3_lock.safe_path(root)
    locked = None
    if lock is not None:
        require(all(value is None for value in (
            patch, facts, locale, facts_sha256, facts_bytes, facts_asset, facts_repo,
            locale_sha256, locale_bytes, locale_asset, locale_repo, trusted_lock,
        )), "--lock cannot be combined with target or owner overrides")
        locked = v3_lock.read_lock(lock)
        patch = locked["target"]["game_patch"]
        realm, web_locale = locked["target"]["realm"], locked["locale"]
    require(isinstance(patch, str) and bool(v3_lock.PATCH_RE.fullmatch(patch)),
            f"Invalid --patch version: {patch!r}")
    require((facts is None) == (locale is None), "Pass both --facts and --locale, or neither")
    discover = locked is None and facts is None
    if discover:
        formal = True
        prepare_pr = True
        require(not any(value is not None for value in (
            facts_sha256, facts_bytes, facts_asset, facts_repo,
            locale_sha256, locale_bytes, locale_asset, locale_repo,
        )), "Discovery does not accept per-owner overrides; pass both explicit tags instead")
    if prepare_pr and facts is not None:
        require(not any(is_local_input(value) for value in (facts, locale)),
                "--prepare-pr requires formal Release inputs, not local candidates")
    require(realm in ("international", "china"), f"Invalid --realm: {realm!r}")
    require(isinstance(web_locale, str) and bool(bundle.LANGUAGE_TAG.fullmatch(web_locale)),
            f"Invalid --web-locale: {web_locale!r}")
    if offline is None:
        effective_offline = not (fetch or (discover and trusted_lock is None))
    else:
        require(not (fetch and offline), "Cannot combine --fetch with --offline")
        effective_offline = offline

    out_dir = v3_lock.safe_cache_path(
        root, out if out is not None else default_out_dir(root, patch), must_not_exist=True
    )
    lock_path = v3_lock.safe_cache_path(
        root, lock_out if lock_out is not None else out_dir / "data.lock.v3.json", must_not_exist=True
    )
    cache_dir = v3_lock.safe_cache_path(
        root,
        cache if cache is not None else root / ".cache/data-import-downloads",
        must_not_exist=False,
    )
    _check_non_overlapping_outputs(out_dir, lock_path, cache_dir)

    trusted_lock_doc = (
        v3_lock.read_lock(trusted_lock, allow_candidate=False, release_base=release_base)
        if trusted_lock is not None else None
    )

    pobr_pack_bin = resolve_pobr_pack(root, pobr_pack)
    rules_dir = v3_lock.safe_path(rules if rules is not None else root / "rules")
    require(rules_dir.is_dir(), f"Rules directory not found: {rules_dir}")
    owned_config_dir = v3_lock.safe_path(
        owned_config_options if owned_config_options is not None
        else root / "crates/pobr-gamedata/src/domains/config_options"
    )
    require(owned_config_dir.is_dir(), f"Owned config options directory not found: {owned_config_dir}")
    cache_dir.mkdir(parents=True, exist_ok=True)

    # Resolve facts and locale inputs.
    def resolve_owner(kind, value, expected_sha, expected_bytes, asset, repo):
        if is_local_input(value):
            require(not formal, f"Formal mode rejects local path for '{kind}': {value}")
            entry, raw = v3_lock.resolve_local_candidate(
                kind, value, expected_sha256=expected_sha, expected_bytes=expected_bytes
            )
            return entry, raw, "local_candidate"
        entry, raw = v3_lock.resolve_release_input(
            kind, value, cache_dir,
            patch=patch, asset=asset, repository=repo, offline=effective_offline,
            expected_sha256=expected_sha, expected_bytes=expected_bytes,
            trusted_lock=trusted_lock_doc,
            fetcher=release_fetcher, release_base=release_base,
        )
        return entry, raw, f"release:{entry['repository']}@{entry['tag']}/{entry['asset']}"

    if discover:
        if effective_offline:
            require(trusted_lock_doc is not None and trusted_lock_doc["target"] == {
                "game": "poe2", "game_patch": patch, "realm": realm,
            } and trusted_lock_doc["locale"] == web_locale,
                "Offline patch discovery needs a matching --trusted-lock; discovery cannot infer latest offline")
            locked = trusted_lock_doc
        else:
            facts, locale = (v3_lock.discover_release(kind, patch, release_pages) for kind in v3_lock.OWNERS)

    seed_spec = dict(v3_lock.DEFAULT_COMPAT_SEED) if locked is None else locked["compat_seed"]
    require(seed_spec == v3_lock.DEFAULT_COMPAT_SEED, "This pipeline requires the fixed compat_seed pin")
    if locked is not None:
        facts_entry, locale_entry = (locked["inputs"][kind] for kind in v3_lock.OWNERS)
        facts_raw, locale_raw = (
            v3_lock.acquire_locked_owner(entry, cache_dir, offline=effective_offline, fetcher=release_fetcher)
            for entry in (facts_entry, locale_entry)
        )
        facts_source = f"locked-release:{facts_entry['tag']}/{facts_entry['asset']}"
        locale_source = f"locked-release:{locale_entry['tag']}/{locale_entry['asset']}"
    else:
        facts_entry, facts_raw, facts_source = resolve_owner(
            "facts", facts, facts_sha256, facts_bytes, facts_asset, facts_repo
        )
        locale_entry, locale_raw, locale_source = resolve_owner(
            "locale", locale, locale_sha256, locale_bytes, locale_asset, locale_repo
        )

    allow_candidate = not formal and any(entry.get("candidate") is True for entry in (facts_entry, locale_entry))
    lock_doc = locked or v3_lock.build_lock(
        patch, facts_entry, locale_entry,
        realm=realm, locale=web_locale, compat_seed=seed_spec,
        allow_candidate=allow_candidate, release_base=release_base,
    )
    v3_lock.require_owner_targets(lock_doc, facts_raw, locale_raw)
    seed_raw, seed_source = v3_lock.acquire_compat_seed(
        seed_spec, cache_dir,
        local_zip=compat_seed, local_repo=compat_seed_repo,
        offline=effective_offline, fetcher=git_fetcher,
    )

    # Create fresh output directory only after input pins are verified.
    out_dir.parent.mkdir(parents=True, exist_ok=True)
    out_dir.mkdir()
    out_data = out_dir / "data"
    out_web_pack = out_dir / "web-pack"
    out_config_rel = out_dir / "configGameRelevance.json"
    out_coverage_report = out_dir / "coverage-report.json"

    with tempfile.TemporaryDirectory(prefix=".patch-sync-stage-", dir=out_dir) as temp:
        staged = v3_lock.stage_verified_archives(
            Path(temp) / "inputs",
            {
                "facts.zip": (facts_raw, facts_entry),
                "locale.zip": (locale_raw, locale_entry),
                "compat-seed.zip": (seed_raw, seed_spec),
            },
        )
        cmd = v3_lock.compiler_command(pobr_pack_bin, staged, rules_dir, owned_config_dir, out_data,
                                       out_web_pack, web_locale, out_config_rel, strict,
                                       coverage_report=out_coverage_report)
        proc = runner(cmd, cwd=root, capture_output=True, text=True, check=False)
        (out_dir / "pack.log").write_text((proc.stdout or "") + (proc.stderr or ""), encoding="utf-8")
        require(proc.returncode == 0,
                f"pobr-pack build failed (exit {proc.returncode}); see {out_dir / 'pack.log'}")

    coverage_issues = read_coverage_report(out_coverage_report, strict=strict)

    # Independently verify compiled outputs across every identity layer.
    require(regular(out_data / "CURRENT") == (patch + "\n").encode("utf-8"),
            "Compiled data/CURRENT does not match requested --patch")
    snapshot_files, full_snapshot_runtime_identity = bundle.data_inputs(out_data, patch)
    full_manifest_raw = regular(out_data / patch / "manifest.json")
    full_manifest = bundle.decode(full_manifest_raw)

    web_release, _, web_payloads = runtime_pack.read_release(out_web_pack)
    require(web_release["version"] == patch, "Web pack version mismatch")
    require(web_release["target"]["realm"] == realm, "Web pack realm mismatch")
    require(web_release["locale"] == web_locale, "Web pack locale mismatch")
    web_manifest_raw = web_payloads["manifest.json"]

    config_rel_raw = regular(out_config_rel)
    bundle.decode(config_rel_raw)

    outputs_summary = {
        "full_snapshot": {
            "data_root": str(out_data),
            "data_version": patch,
            "manifest": {
                "bytes": len(full_manifest_raw),
                "sha256": sha(full_manifest_raw),
            },
            "runtime_identity": full_snapshot_runtime_identity,
            "file_count": len(snapshot_files),
            "locales": list(full_manifest.get("languages", [])),
        },
        "web_pack": {
            "path": str(out_web_pack),
            "locale": web_release["locale"],
            "manifest": {
                "bytes": len(web_manifest_raw),
                "sha256": sha(web_manifest_raw),
            },
            "runtime_identity": web_release["runtime_identity"],
            "release_id": web_release["release_id"],
            "blocks": [
                {"path": b["path"], "bytes": b["bytes"], "sha256": b["sha256"]}
                for b in web_release["blocks"]
            ],
        },
        "config_relevance": {
            "path": str(out_config_rel),
            "bytes": len(config_rel_raw),
            "sha256": sha(config_rel_raw),
        },
    }

    input_summary = {
        "facts": {"source": facts_source, "bytes": facts_entry["bytes"], "sha256": facts_entry["sha256"]},
        "locale": {"source": locale_source, "bytes": locale_entry["bytes"], "sha256": locale_entry["sha256"]},
        "compat_seed": {
            "source": f"{seed_source}:{seed_spec['repository']}@{seed_spec['tag']}/{seed_spec['path']}",
            "bytes": seed_spec["bytes"],
            "sha256": seed_spec["sha256"],
        },
    }

    verifications = {
        "snapshot_integrity": {"ran": True, "passed": True},
        "web_pack_verify": {
            "ran": True,
            "passed": True,
            "runtime_identity": web_release["runtime_identity"],
            "release_id": web_release["release_id"],
        },
    }

    if verify_display:
        verifications["display_audit"] = run_display_verification(
            root, out_data, patch, out_dir, build_paths=display_builds, runner=runner
        )
    else:
        verifications["display_audit"] = {"ran": False, "passed": None}

    baseline_patch_dir = None
    if baseline_data is not None:
        _, _, baseline_patch_dir = resolve_baseline_snapshot(baseline_data)

    if verify_l2 or require_zero_l2:
        verifications["l2"] = run_l2_verification(
            root, out_data, patch, full_snapshot_runtime_identity, out_dir,
            baseline_patch_dir=baseline_patch_dir, runner=runner,
        )
        if require_zero_l2:
            l2 = verifications["l2"]
            l2["passed"] = l2["passed"] and l2["l2_zero_diff"] is True
    else:
        verifications["l2"] = {"ran": False, "passed": None, "report_valid": None, "l2_zero_diff": None}

    diff_json, diff_md = build_diff_report(
        out_data, patch, outputs_summary, input_summary,
        baseline_data=baseline_data,
        baseline_config_relevance=baseline_config_relevance,
        candidate_config_relevance=out_config_rel,
        verifications=verifications,
        coverage_issues=coverage_issues,
    )

    v3_lock.write_lock(lock_path, lock_doc, allow_candidate=allow_candidate, release_base=release_base)
    diff_json_path = out_dir / "diff-report.json"
    diff_md_path = out_dir / "diff-report.md"
    write(diff_json_path, encoded(diff_json))
    write(diff_md_path, (diff_md + "\n").encode("utf-8"))

    all_passed = all(
        detail.get("passed") is True
        for detail in verifications.values()
        if detail.get("ran", True)
    )
    receipt = {
        "schema": RECEIPT_SCHEMA,
        "mode": "candidate" if allow_candidate else "formal",
        "selection": ("locked-replay" if locked is not None else "discovered" if discover else "explicit"),
        "strict_pack": strict,
        "adoption": "not-adopted",
        "target": lock_doc["target"],
        "locale": web_locale,
        "lock_path": str(lock_path),
        "diff_report_json": str(diff_json_path),
        "diff_report_md": str(diff_md_path),
        "inputs": input_summary,
        "outputs": outputs_summary,
        "coverage_issues": coverage_issues,
        "classification": diff_json["classification"],
        "verifications": verifications,
        "passed": all_passed,
    }
    if prepare_pr:
        receipt["pr"] = prepare_pr_files(root, out_dir, lock_doc, receipt)
    # Write completion receipt last.
    receipt_path = out_dir / "build-receipt.json"
    write(receipt_path, encoded(receipt))
    return receipt, receipt_path


def build_parser():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("--patch", help="Target patch; discover official owner releases unless both inputs are supplied")
    target.add_argument("--lock", type=Path, help="Rebuild exactly this formal v3 lock (does not discover or activate)")
    parser.add_argument("--prepare-pr", action="store_true", help="Write a lock-only patch and review body; automatic for patch discovery")
    parser.add_argument("--facts", help="RePoE facts Release tag (facts/<patch>-<n>) or local ZIP")
    parser.add_argument("--facts-sha256", help="Expected SHA-256 for facts ZIP (required for local candidate)")
    parser.add_argument("--facts-bytes", type=int, help="Optional expected byte count for facts ZIP")
    parser.add_argument("--facts-asset", help="Explicit Release ZIP asset name for facts")
    parser.add_argument("--facts-repo", help="Facts repository (must match ackness/repoe)")
    parser.add_argument("--locale", help="Locale Release tag (locale/<patch>-<m>) or local ZIP")
    parser.add_argument("--locale-sha256", help="Expected SHA-256 for locale ZIP (required for local candidate)")
    parser.add_argument("--locale-bytes", type=int, help="Optional expected byte count for locale ZIP")
    parser.add_argument("--locale-asset", help="Explicit Release ZIP asset name for locale")
    parser.add_argument("--locale-repo", help="Locale repository (must match ackness/poe2-zh-cn-stats)")
    parser.add_argument("--compat-seed", type=Path, help="Local override path for the fixed compat_seed ZIP (pin still enforced)")
    parser.add_argument("--compat-seed-repo", type=Path, help="Local trusted RePoE Git repo to read the pinned compat_seed blob")
    parser.add_argument("--realm", choices=("international", "china"))
    parser.add_argument("--web-locale", help="Primary Web pack locale (default: zh-CN)")
    parser.add_argument("--out", type=Path, help="Fresh candidate output directory under .cache/")
    parser.add_argument("--lock-out", type=Path, help="Fresh candidate v3 lock output path under .cache/ (default: <out>/data.lock.v3.json)")
    parser.add_argument("--trusted-lock", type=Path, help="Optional prior formal v3 lock whose Release pins authorize offline replay")
    parser.add_argument("--cache", type=Path, help="Content-addressed download cache directory under .cache/")
    parser.add_argument("--pobr-pack", type=Path, help="Path to pobr-pack binary (default: target/release/pobr-pack)")
    parser.add_argument("--rules", type=Path, help="Path to evergreen rules/ directory (default: rules)")
    parser.add_argument("--owned-config-options", type=Path, help="Path to PoBR-owned config_options directory")
    parser.add_argument("--baseline-data", type=Path, help="Optional baseline data root or patch dir for diff report")
    parser.add_argument("--baseline-config-relevance", type=Path, help="Optional baseline configGameRelevance.json to diff against")
    parser.add_argument("--formal", action="store_true", help="Formal mode: reject local candidate paths")
    transport = parser.add_mutually_exclusive_group()
    transport.add_argument("--fetch", action="store_true", help="Allow owner asset and seed downloads (automatic for patch discovery)")
    transport.add_argument("--offline", action="store_true", help="Never access the network; patch-only replay needs --trusted-lock")
    parser.add_argument("--strict", action="store_true", help="Pass --strict to pobr-pack build")
    parser.add_argument("--verify-display", action="store_true", help="Run strict display audit against <out>/data without touching active data/")
    parser.add_argument("--display-builds", action="append", type=Path, help="Optional build code/dir(s) for --verify-display")
    parser.add_argument("--verify-l2", action="store_true", help="Require a valid candidate L2 report; preserve any numeric changes for review")
    parser.add_argument("--require-zero-l2", action="store_true", help="Also fail on numeric L2 changes (implies --verify-l2)")
    parser.add_argument("--json", action="store_true", help="Print full receipt JSON to stdout")
    return parser


def main(argv=None, root=ROOT, runner=subprocess.run):
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.lock is not None and (args.realm is not None or args.web_locale is not None):
        parser.error("--lock sets realm and Web locale; overrides are not allowed")
    try:
        receipt, receipt_path = sync_patch(
            root=root,
            patch=args.patch,
            lock=args.lock,
            prepare_pr=args.prepare_pr,
            facts=args.facts,
            locale=args.locale,
            facts_sha256=args.facts_sha256,
            facts_bytes=args.facts_bytes,
            facts_asset=args.facts_asset,
            facts_repo=args.facts_repo,
            locale_sha256=args.locale_sha256,
            locale_bytes=args.locale_bytes,
            locale_asset=args.locale_asset,
            locale_repo=args.locale_repo,
            compat_seed=args.compat_seed,
            compat_seed_repo=args.compat_seed_repo,
            realm=args.realm or "international",
            web_locale=args.web_locale or "zh-CN",
            out=args.out,
            lock_out=args.lock_out,
            trusted_lock=args.trusted_lock,
            cache=args.cache,
            pobr_pack=args.pobr_pack,
            rules=args.rules,
            owned_config_options=args.owned_config_options,
            baseline_data=args.baseline_data,
            baseline_config_relevance=args.baseline_config_relevance,
            formal=args.formal,
            fetch=args.fetch,
            offline=True if args.offline else None,
            strict=args.strict,
            verify_display=args.verify_display,
            display_builds=args.display_builds,
            verify_l2=args.verify_l2,
            require_zero_l2=args.require_zero_l2,
            runner=runner,
        )
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"patch:sync: error: {error}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(receipt, ensure_ascii=False, indent=2))
    else:
        out = receipt["outputs"]
        print(f"patch:sync ({receipt['mode']}): {receipt['target']['game_patch']} — {receipt['classification']}")
        print(f"  receipt:   {receipt_path}")
        print(f"  v3 lock:   {receipt['lock_path']}")
        print(f"  diff md:   {receipt['diff_report_md']}")
        print(f"  snapshot:  manifest={out['full_snapshot']['manifest']['sha256']} runtime_identity={out['full_snapshot']['runtime_identity']}")
        print(f"  web-pack:  [{out['web_pack']['locale']}] runtime_identity={out['web_pack']['runtime_identity']} release_id={out['web_pack']['release_id']}")
        print(f"  relevance: {out['config_relevance']['sha256']} ({out['config_relevance']['bytes']} bytes)")
        cov = receipt.get("coverage_issues") or {}
        if cov.get("total_issues"):
            print(f"  coverage:  {cov['total_issues']} forward issues ({cov['by_domain']})")
    return 0 if receipt["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
