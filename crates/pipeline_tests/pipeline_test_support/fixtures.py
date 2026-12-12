"""Pre-compiled PTX and specification fixture loaders."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path

SUITE_ROOT = Path(__file__).resolve().parent.parent
CUDA_DIR = SUITE_ROOT / "cuda"
PTX_DIR = SUITE_ROOT / "ptx"
SPECS_DIR = SUITE_ROOT / "specs"


@dataclass(frozen=True)
class Fixture:
    """A pre-compiled PTX file paired with its specification text."""

    ptx_path: Path
    ptx: str
    spec: str


def load_fixture(stem: str) -> Fixture:
    """Load `ptx/<stem>.ptx` and `specs/<stem>.spec`."""
    ptx_path = PTX_DIR / f"{stem}.ptx"
    spec_path = SPECS_DIR / f"{stem}.spec"
    return Fixture(
        ptx_path=ptx_path,
        ptx=ptx_path.read_text(encoding="utf-8"),
        spec=spec_path.read_text(encoding="utf-8"),
    )
