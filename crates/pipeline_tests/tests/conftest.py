"""Ensure `pipeline_test_support` is importable regardless of pytest rootdir."""

import sys
from pathlib import Path

SUITE_ROOT = str(Path(__file__).resolve().parent.parent)
if SUITE_ROOT not in sys.path:
    sys.path.insert(0, SUITE_ROOT)
