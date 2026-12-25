#!/usr/bin/env python3
"""E5 Locale Independence Experiment.

Proves that translatable entity/scope keys can be extracted directly from locked
`repoe-facts-*.zip` with ZERO Rust toolchain, ZERO `pobr-pack`, and ZERO
`compat_seed`, and diffs the extracted surface against `pobr-locale-*.zip`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import zipfile


def sha256_file(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def extract_facts_display_surface(fz: zipfile.ZipFile) -> dict[str, set[str]]:
    dt = json.loads(fz.read("display-tables/default/tables.json"))
    field_map = {
        "ActiveSkills.Description": ("ActiveSkills", "Description"),
        "Ascendancy.Name": ("Ascendancy", "Name"),
        "BaseItemTypes.Name": ("BaseItemTypes", "Name"),
        "Characters.Name": ("Characters", "Name"),
        "GemEffects.SupportText": ("GemEffects", "SupportText"),
        "ItemClasses.Name": ("ItemClasses", "Name"),
        "MonsterVarieties.Name": ("MonsterVarieties", "Name"),
        "PassiveSkills.Name": ("PassiveSkills", "Name"),
    }
    surface: dict[str, set[str]] = {}
    for scope, (table_name, col) in field_map.items():
        rows = dt.get(table_name, {}).get("rows", [])
        ids: set[str] = set()
        for row in rows:
            vals = row.get("values", {})
            ent_id = vals.get("Id")
            text = vals.get(col)
            if isinstance(ent_id, str) and ent_id and isinstance(text, str) and text.strip():
                ids.add(ent_id)
        surface[scope] = ids

    # Also extract BaseItemTypes IDs and PassiveSkills display names from core facts tables.
    base_rows = json.loads(fz.read("facts/tables/BaseItemTypes.json"))["rows"]
    surface["facts.BaseItemTypes.Id"] = {
        r["values"]["Id"] for r in base_rows if isinstance(r["values"].get("Id"), str)
    }
    passive_rows = dt.get("PassiveSkills", {}).get("rows", [])
    surface["facts.PassiveSkills.DisplayName"] = {
        r["values"]["Name"]
        for r in passive_rows
        if isinstance(r.get("values", {}).get("Name"), str) and r["values"]["Name"].strip()
    }
    return surface


def main() -> int:
    ap = argparse.ArgumentParser(description="E5 facts-only locale independence check")
    ap.add_argument("--facts", required=True)
    ap.add_argument("--locale", required=True)
    ap.add_argument("--facts-sha256", required=True)
    ap.add_argument("--locale-sha256", required=True)
    args = ap.parse_args()

    facts_sha = sha256_file(args.facts)
    locale_sha = sha256_file(args.locale)
    if facts_sha != args.facts_sha256:
        sys.stderr.write(f"facts sha256 mismatch: {facts_sha}\n")
        return 2
    if locale_sha != args.locale_sha256:
        sys.stderr.write(f"locale sha256 mismatch: {locale_sha}\n")
        return 2

    with zipfile.ZipFile(args.facts) as fz, zipfile.ZipFile(args.locale) as lz:
        facts_manifest = json.loads(fz.read("manifest.json"))
        patch = facts_manifest["target"]["game_patch"]
        surface = extract_facts_display_surface(fz)

        dtx = json.loads(lz.read(f"data/{patch}/i18n/zh-CN/display_texts.json"))
        base_items_zh = json.loads(lz.read(f"data/{patch}/i18n/zh-CN/base_items.json"))
        passive_names_zh = json.loads(lz.read(f"data/{patch}/i18n/zh-CN/passive_names.json"))

        total_native_scope_keys = 0
        matched_native_scope_keys = 0
        pobr_only_scope_keys = 0
        scope_report = {}

        for scope, entries in sorted(dtx.get("scopes", {}).items()):
            keys = set(entries.keys())
            if scope.startswith("PoBR."):
                pobr_only_scope_keys += len(keys)
                scope_report[scope] = {"locale_keys": len(keys), "pobr_ui_only": True}
                continue
            facts_keys = surface.get(scope, set())
            hit = len(keys & facts_keys)
            miss = len(keys - facts_keys)
            total_native_scope_keys += len(keys)
            matched_native_scope_keys += hit
            scope_report[scope] = {
                "locale_keys": len(keys),
                "facts_candidates": len(facts_keys),
                "covered_directly_by_facts": hit,
                "missing_in_facts": miss,
                "facts_only_candidates": len(facts_keys - keys),
            }

        base_keys = set(base_items_zh.keys())
        base_hit = len(base_keys & surface["facts.BaseItemTypes.Id"])
        passive_keys = set(passive_names_zh.keys())
        passive_hit = len(passive_keys & surface["facts.PassiveSkills.DisplayName"])

        report = {
            "patch": patch,
            "facts_sha256": facts_sha,
            "locale_sha256": locale_sha,
            "native_display_scopes": {
                "matched": matched_native_scope_keys,
                "total": total_native_scope_keys,
                "coverage_pct": round(
                    matched_native_scope_keys * 100.0 / max(total_native_scope_keys, 1), 2
                ),
            },
            "pobr_synthetic_scopes_total": pobr_only_scope_keys,
            "base_items_id_coverage": {
                "matched": base_hit,
                "total": len(base_keys),
                "coverage_pct": round(base_hit * 100.0 / max(len(base_keys), 1), 2),
            },
            "passive_names_coverage": {
                "matched": passive_hit,
                "total": len(passive_keys),
                "coverage_pct": round(passive_hit * 100.0 / max(len(passive_keys), 1), 2),
            },
            "scopes": scope_report,
        }
        print(json.dumps(report, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
