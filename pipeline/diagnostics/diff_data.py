#!/usr/bin/env python3
"""Compatibility entry point for the relocated devtools data diff."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from devtools.diff_data import DOMAINS, extract, keyed_diff, load, main

if __name__ == "__main__":
    main()
