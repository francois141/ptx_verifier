"""Launch configuration helpers wrapping `revolta.Config`."""

from __future__ import annotations

import revolta

ARRAY_ALIGN = 0x10000


def build_config(
    block: tuple[int, int, int],
    arrays: list[tuple[str, int, int, revolta.ArrayKind]],
    params: list[revolta.Param],
    grid: tuple[int, int, int] = (1, 1, 1),
    dynamic_shared_bytes: int = 0,
) -> revolta.Config:
    """Build a launch Config with 64 KiB-aligned arrays and ordered parameters."""
    config = revolta.Config(
        block=block,
        grid=grid,
        dynamic_shared_bytes=dynamic_shared_bytes,
    )
    # Place each array past the previous one on the next 64 KiB boundary.
    next_base = ARRAY_ALIGN
    for name, elem_width, length, kind in arrays:
        config.add_array(revolta.ArrayDef(name, next_base, elem_width, length, kind))
        byte_len = max(elem_width * length, 1)
        aligned_span = ((byte_len + ARRAY_ALIGN - 1) // ARRAY_ALIGN) * ARRAY_ALIGN
        next_base += aligned_span
    for param in params:
        config.add_param(param)
    return config
