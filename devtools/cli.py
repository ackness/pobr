"""Command line for PoBR developer tools."""
import argparse
import binascii
import subprocess
import sys
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

from . import ROOT, ascendancy, benchmarks, diagnostics, ingest


def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    # The report parsers own their complete argv (including help and errors).
    # Internal entry options precede the group so they cannot eat report flags.
    caller = None
    setup_oracle = False
    if argv[:1] == ["--setup-oracle"]:
        setup_oracle = True
        argv = argv[1:]
    elif len(argv) >= 2 and argv[0] == "--caller":
        caller = Path(argv[1])
        argv = argv[2:]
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
            mode.add_argument("--output", type=Path, default=ROOT / "examples/demo-bd-test/builds")
        else:
            module.add_arguments(mode)
    args = parser.parse_args(argv)
    if args.mode != "ingest" and not 1 <= args.timeout <= 120:
        modes.choices[args.mode].error("--timeout must be between 1 and 120 seconds")
    if args.mode == "ascendancy":
        args.set = Path.cwd() / args.set
    try:
        return args.collect(args)
    except (ValueError, KeyError, OSError, subprocess.TimeoutExpired, ET.ParseError,
            binascii.Error, zlib.error) as error:
        print(f"Acquisition failed: {error}", file=sys.stderr)
        return 1
