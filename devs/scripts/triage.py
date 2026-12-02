#!/usr/bin/env python3
"""Compatibility entry point for the relocated devtools implementation."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from devtools.triage import build_dirs, main

if __name__ == "__main__":
    sys.exit(main())
