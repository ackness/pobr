#!/usr/bin/env python3
"""Compatibility entry point for `devtools ninja benchmarks`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from devtools.cli import main

if __name__ == "__main__":
    sys.exit(main(["ninja", "benchmarks", *sys.argv[1:]]))
