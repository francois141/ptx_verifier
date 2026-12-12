"""Launch configuration helpers: the `dict` of launch-file keys `revolta.solve` takes."""

from __future__ import annotations


def build_config(
    block: tuple[int, int, int],
    arrays: list[tuple[str, str, int]],
    params: list[dict],
    grid: tuple[int, int, int] = (1, 1, 1),
    dynamic_shared_bytes: int = 0,
) -> dict:
    """A launch of f32 `arrays` (name, kind, length), laid out by Revolta on 64 KiB boundaries."""
    return {
        "block": list(block),
        "grid": list(grid),
        "dynamic_shared_bytes": dynamic_shared_bytes,
        "arrays": [
            {"name": name, "kind": kind, "dtype": "f32", "shape": [length]}
            for name, kind, length in arrays
        ],
        "params": params,
    }
