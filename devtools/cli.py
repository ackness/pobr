"""Command line for PoBR developer tools."""
import argparse
import binascii
import importlib
import subprocess
import sys
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

from . import ROOT, ascendancy, benchmarks, diagnostics, ingest

COMMANDS = {
    "dev": ("devtools.dev", "Repository development commands: Cargo wrappers, gate, warm, deps, vendor, data status"),
    "ci-plan": ("devtools.ci_plan", "Select CI checks from the changed file range"),
    "check-pr": ("devtools.check_pr", "Run offline local PR checks plus affected-crate Rust tests"),
    "e2e": ("devtools.e2e", "Run tiered local Playwright suites"),
    "web-preview": ("devtools.web_preview", "Build and serve the local Web preview or Cloudflare tunnel"),
    "data:accept": ("devtools.accept_data", "Run post-bump acceptance checks (package, current corpus, display, browser smoke)"),
    "data:migrate": ("devtools.data_migrate", "Collect data migration measurements and review-only drafts"),
    "patch:status": ("devtools.patch_status", "Read-only cross-repository patch handoff evidence"),
    "patch:sync": ("devtools.patch_sync", "Build a candidate v3 lock and offline runtime snapshot in .cache/"),
    "patch:sync:pr": ("devtools.patch_sync_pr", "Verify published owner Releases and prepare or open a v3 review PR"),
    "check-docs": ("devtools.check_docs", "Check Markdown relative links and heading anchors offline"),
    "translation-coverage": ("devtools.translation_coverage", "Report game-text translation coverage per language"),
    "config-coverage": ("devtools.config_coverage", "Audit config option consumers across worked builds"),
    "config-relevance": ("devtools.config_relevance", "Regenerate web/src/lib/configGameRelevance.json from active data"),
    "output-coverage": ("devtools.output_coverage", "Measure display-stat breadth and oracle agreement"),
    "cache-report": ("devtools.cache_report", "Report build and cache disk usage without modifying files"),
}


def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    # The subcommand parsers own their complete argv (including help and errors).
    # Internal entry options precede the group so they cannot eat subcommand flags.
    caller = None
    setup_oracle = False
    while argv:
        if argv[0] == "--setup-oracle":
            setup_oracle = True
            argv = argv[1:]
        elif argv[0] == "--caller" and len(argv) >= 2:
            caller = Path(argv[1])
            argv = argv[2:]
        else:
            break
    if argv and argv[0] in COMMANDS:
        module = importlib.import_module(COMMANDS[argv[0]][0])
        if argv[0] == "dev":
            return module.main(argv[1:], caller=caller) or 0
        return module.main(argv[1:]) or 0
    if len(argv) >= 2:
        group, mode = argv[:2]
        if mode in {"data": diagnostics.DATA, "diag": diagnostics.DIAG}.get(group, {}):
            return diagnostics.main(group, mode, argv[2:], caller=caller, setup_oracle=setup_oracle)

    parser = argparse.ArgumentParser(prog="devtools", description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    diagnostics.add_group(commands, "data", "Inspect prepared game data", diagnostics.DATA)
    diagnostics.add_group(commands, "diag", "Inspect builds and game-text support", diagnostics.DIAG)
    ninja = commands.add_parser("ninja", help="Collect and ingest PoE2 reference builds")
    modes = ninja.add_subparsers(dest="mode", required=True)
    for name, module in (("ascendancy", ascendancy), ("benchmarks", benchmarks), ("ingest", ingest)):
        mode = modes.add_parser(name, help=module.__doc__.splitlines()[0],
                                description=module.__doc__,
                                formatter_class=argparse.RawDescriptionHelpFormatter)
        mode.set_defaults(collect=module.collect)
        if module is ingest:
            mode.add_argument("character_json", type=Path)
            mode.add_argument("--output", type=Path, default=ROOT / ".cache/ninja-ingest/builds",
                              help="Fixture directory (default: .cache/ninja-ingest/builds)")
        else:
            module.add_arguments(mode)
    for name, (_, summary) in COMMANDS.items():
        commands.add_parser(name, help=summary)
    args = parser.parse_args(argv)
    if args.mode != "ingest" and not 1 <= args.timeout <= 120:
        modes.choices[args.mode].error("--timeout must be between 1 and 120 seconds")
    if args.mode == "ascendancy":
        args.set = (caller or Path.cwd()) / args.set
    try:
        return args.collect(args)
    except (ValueError, KeyError, OSError, subprocess.TimeoutExpired, ET.ParseError,
            binascii.Error, zlib.error) as error:
        print(f"Acquisition failed: {error}", file=sys.stderr)
        return 1
