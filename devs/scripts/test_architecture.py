"""Offline architectural, boundary, and code-hygiene invariants for PoBR.

Converts rules previously maintained only in unstructured prose (AGENTS.md,
docs/maintainer-guide.md, docs/development-workflow.md, docs/web-contracts.md,
docs/contributing-mods.md, release-pobr/SKILL.md) into fast, deterministic
offline CI checks executed by `devs/scripts/check-workflows.sh`.
"""

import json
from pathlib import Path
import re
import tomllib
import unittest


ROOT = Path(__file__).resolve().parents[2]

WORKSPACE_LIBS = {
    "pobr-data",
    "pobr-calc",
    "pobr-rules",
    "pobr-gamedata",
    "pobr-i18n",
    "pobr-tree",
    "pobr-item",
    "pobr-build",
}
WORKSPACE_APPS_AND_TOOLS = {"pobr-cli", "pobr-wasm", "pobr-pack", "pobr-parity"}
ALL_WORKSPACE_MEMBERS = WORKSPACE_LIBS | WORKSPACE_APPS_AND_TOOLS

ALLOWED_WORKSPACE_NORMAL_DEPS = {
    "pobr-data": set(),
    "pobr-calc": {"pobr-data"},
    "pobr-rules": {"pobr-data", "pobr-calc", "pobr-item"},
    "pobr-gamedata": {"pobr-data"},
    "pobr-i18n": {"pobr-data"},
    "pobr-tree": {"pobr-data"},
    "pobr-item": {"pobr-data"},
    "pobr-build": {
        "pobr-data",
        "pobr-calc",
        "pobr-rules",
        "pobr-gamedata",
        "pobr-i18n",
        "pobr-tree",
        "pobr-item",
    },
    "pobr-cli": {
        "pobr-data",
        "pobr-calc",
        "pobr-rules",
        "pobr-gamedata",
        "pobr-i18n",
        "pobr-build",
    },
    "pobr-wasm": {
        "pobr-data",
        "pobr-calc",
        "pobr-rules",
        "pobr-gamedata",
        "pobr-i18n",
        "pobr-tree",
        "pobr-item",
        "pobr-build",
    },
    "pobr-pack": {"pobr-data"},
    "pobr-parity": {
        "pobr-data",
        "pobr-calc",
        "pobr-rules",
        "pobr-gamedata",
        "pobr-build",
    },
}

TEST_ONLY_FEATURES = frozenset({"test-rules", "test-pins", "test-fixtures", "test-real-data"})
NO_FS_CRATES = (
    "crates/pobr-data",
    "crates/pobr-calc",
    "crates/pobr-i18n",
    "crates/pobr-item",
    "crates/pobr-tree",
)
POBR_RULES_ALLOWED_FS = frozenset({
    "crates/pobr-rules/src/parse/mod_parser/test_data.rs",
    "crates/pobr-rules/src/parse/mod_parser/test_rules.rs",
})


def _load_toml(path: Path) -> dict:
    return tomllib.loads(path.read_text(encoding="utf-8"))


def _prod_rust_source(path: Path) -> str:
    """Return Rust source preceding an inline `#[cfg(test)]` module."""
    return path.read_text(encoding="utf-8").split("#[cfg(test)]", 1)[0]


def _member_manifests() -> dict[str, tuple[Path, dict]]:
    root_manifest = _load_toml(ROOT / "Cargo.toml")
    out: dict[str, tuple[Path, dict]] = {}
    for member in root_manifest["workspace"]["members"]:
        manifest_path = ROOT / member / "Cargo.toml"
        data = _load_toml(manifest_path)
        out[data["package"]["name"]] = (manifest_path, data)
    return out


class RustWorkspaceArchitectureTests(unittest.TestCase):
    def test_workspace_membership_profiles_and_edition_invariants(self):
        root = _load_toml(ROOT / "Cargo.toml")
        self.assertEqual(root["workspace"]["package"]["edition"], "2024")
        self.assertEqual(root["profile"]["dev"]["debug"], "line-tables-only")
        self.assertIs(root["profile"]["dev"]["incremental"], False)
        self.assertEqual(root["profile"]["dev"]["package"]["*"]["opt-level"], 3)

        members = _member_manifests()
        self.assertEqual(set(members), ALL_WORKSPACE_MEMBERS)
        for name, (path, data) in members.items():
            pkg = data["package"]
            self.assertEqual(pkg.get("edition"), {"workspace": True}, f"{name} must inherit edition")
            self.assertEqual(data.get("lints"), {"workspace": True}, f"{name} must inherit workspace lints")
            version = pkg.get("version")
            if name in WORKSPACE_APPS_AND_TOOLS:
                self.assertEqual(version, {"workspace": True}, f"{name} must inherit workspace version")
            else:
                self.assertIsInstance(version, str, f"library crate {name} keeps its own version, not workspace")
            self.assertNotIn("buff-pass-aura", data.get("features", {}), f"deleted feature in {path}")

    def test_crate_dependency_boundaries_and_purity(self):
        members = _member_manifests()
        for name, (_, data) in members.items():
            normal_deps = data.get("dependencies", {})
            ws_deps = set(normal_deps) & ALL_WORKSPACE_MEMBERS
            allowed = ALLOWED_WORKSPACE_NORMAL_DEPS[name]
            self.assertTrue(
                ws_deps <= allowed,
                f"{name} has disallowed normal workspace deps: {sorted(ws_deps - allowed)}",
            )
            # Production apps must never pull in parity, pack, or non-optional ts-rs.
            if name in {"pobr-cli", "pobr-wasm"}:
                self.assertNotIn("pobr-parity", normal_deps)
                self.assertNotIn("pobr-pack", normal_deps)
                self.assertNotIn("ts-rs", normal_deps)
            # Test helper features must never be enabled in normal [dependencies].
            for dep_name, spec in normal_deps.items():
                if isinstance(spec, dict):
                    feats = set(spec.get("features", []))
                    leaked = feats & TEST_ONLY_FEATURES
                    self.assertEqual(
                        leaked,
                        set(),
                        f"{name} enables test-only features {sorted(leaked)} on normal dep {dep_name}",
                    )

        # `pobr-calc` stays pure math: only required normal deps are `pobr-data` and `thiserror`.
        calc_deps = members["pobr-calc"][1]["dependencies"]
        required_calc_deps = {
            dep for dep, spec in calc_deps.items()
            if not (isinstance(spec, dict) and spec.get("optional") is True)
        }
        self.assertEqual(required_calc_deps, {"pobr-data", "thiserror"})
        for forbidden in ("regex", "aho-corasick", "serde_json"):
            self.assertNotIn(forbidden, calc_deps)

    def test_pure_crates_have_no_production_filesystem_io(self):
        violations: list[str] = []
        for crate_dir in NO_FS_CRATES:
            for rs in sorted((ROOT / crate_dir / "src").rglob("*.rs")):
                if "std::fs" in _prod_rust_source(rs):
                    violations.append(rs.relative_to(ROOT).as_posix())
        for rs in sorted((ROOT / "crates/pobr-rules/src").rglob("*.rs")):
            rel = rs.relative_to(ROOT).as_posix()
            if rel in POBR_RULES_ALLOWED_FS:
                continue
            if "std::fs" in _prod_rust_source(rs):
                violations.append(rel)
        self.assertEqual(violations, [], f"Disallowed std::fs in pure crate prod src: {violations}")

    def test_debug_env_switches_use_dbg_env_macro_not_raw_std_env(self):
        env_var_re = re.compile(r'std::env::var(?:_os)?\s*\(\s*"(POBR_DBG_|POBR_GATE_DENY)')
        violations: list[str] = []
        for base in ("crates", "apps"):
            for rs in sorted((ROOT / base).rglob("src/**/*.rs")):
                rel = rs.relative_to(ROOT).as_posix()
                if rel == "crates/pobr-calc/src/dbg_env.rs":
                    continue
                if env_var_re.search(_prod_rust_source(rs)):
                    violations.append(rel)
        self.assertEqual(violations, [], f"Use dbg_env! for POBR_DBG_*/POBR_GATE_DENY: {violations}")

    def test_wasm_thin_shell_line_budget_and_schema_version_parity(self):
        wasm_lib = (ROOT / "apps/pobr-wasm/src/lib.rs").read_text(encoding="utf-8")
        ts_types = (ROOT / "web/src/api/types.ts").read_text(encoding="utf-8")
        rust_ver = re.search(r"pub\s+const\s+SCHEMA_VERSION\s*:\s*u32\s*=\s*(\d+)\s*;", wasm_lib)
        ts_ver = re.search(r"export\s+const\s+EXPECTED_SCHEMA_VERSION\s*=\s*(\d+)\s*;", ts_types)
        self.assertIsNotNone(rust_ver, "missing pub const SCHEMA_VERSION in apps/pobr-wasm/src/lib.rs")
        self.assertIsNotNone(ts_ver, "missing export const EXPECTED_SCHEMA_VERSION in web/src/api/types.ts")
        self.assertEqual(
            int(rust_ver.group(1)),
            int(ts_ver.group(1)),
            "SCHEMA_VERSION in pobr-wasm must match EXPECTED_SCHEMA_VERSION in web/src/api/types.ts",
        )

        nonempty = 0
        for rs in sorted((ROOT / "apps/pobr-wasm/src").rglob("*.rs")):
            if rs.name == "typescript.rs":
                continue
            nonempty += sum(1 for line in _prod_rust_source(rs).splitlines() if line.strip())
        self.assertLess(
            nonempty,
            1500,
            f"apps/pobr-wasm/src production non-empty lines ({nonempty}) exceeded 1500-line thin-shell budget",
        )


class WebAndDataHygieneTests(unittest.TestCase):
    def test_tracked_shared_rules_stay_in_sync_between_rules_and_data(self):
        for name in ("local_mods.json", "special_mods.json"):
            a = (ROOT / "rules/common" / name).read_bytes()
            b = (ROOT / "data/overlay-common" / name).read_bytes()
            self.assertEqual(
                a,
                b,
                f"rules/common/{name} and data/overlay-common/{name} drifted; update both identically",
            )

    def test_web_storage_keys_json_imports_and_no_read_again_after_boot(self):
        storage_leaks: list[str] = []
        read_again_hits: list[str] = []
        json_import_re = re.compile(r"""from\s+['"][^'"]+\.json['"]""")
        missing_with_json: list[str] = []
        for path in sorted((ROOT / "web/src").rglob("*")):
            if not path.is_file() or path.suffix not in {".ts", ".tsx", ".mjs", ".js"}:
                continue
            rel = path.relative_to(ROOT).as_posix()
            text = path.read_text(encoding="utf-8", errors="replace")
            if ".test." not in path.name:
                if "pobr-v2-" in text and rel != "web/src/lib/sessionStorage.ts":
                    storage_leaks.append(rel)
                if "readAgainAfterBoot" in text:
                    read_again_hits.append(rel)
                if path.parent == ROOT / "web/src/lib" and path.suffix == ".ts":
                    for lineno, line in enumerate(text.splitlines(), 1):
                        if json_import_re.search(line) and "with" not in line:
                            missing_with_json.append(f"{rel}:{lineno}")
        self.assertEqual(storage_leaks, [], f"pobr-v2-* keys belong only in sessionStorage.ts: {storage_leaks}")
        self.assertEqual(read_again_hits, [], f"Retired readAgainAfterBoot reintroduced: {read_again_hits}")
        self.assertEqual(
            missing_with_json,
            [],
            f"JSON imports in web/src/lib/*.ts need `with {{ type: 'json' }}` for Node/Playwright: {missing_with_json}",
        )

    def test_e2e_browser_native_shortcuts_use_control_or_meta(self):
        bad_shortcut = re.compile(r"""['"]Control\+[acvxACVX]['"]""")
        hits: list[str] = []
        for spec in sorted((ROOT / "web/e2e").rglob("*.ts")):
            rel = spec.relative_to(ROOT).as_posix()
            for lineno, line in enumerate(spec.read_text(encoding="utf-8").splitlines(), 1):
                if bad_shortcut.search(line):
                    hits.append(f"{rel}:{lineno}: {line.strip()}")
        self.assertEqual(hits, [], f"Use ControlOrMeta+ instead of hardcoded Control+ for clipboard/select: {hits}")


if __name__ == "__main__":
    unittest.main()
