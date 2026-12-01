"""Guard the fast/legacy Geometer boundary, including cache identity."""

from dataclasses import replace

import pytest
from kicad_cruncher.kicad_cruncher_pcb_svg_projection import (
    _AssemblyProjectionCache,
    _AssemblyProjectionOptions,
)


def test_fast_defaults_and_legacy_controls_are_explicit() -> None:
    cache = _AssemblyProjectionCache()
    options = _AssemblyProjectionOptions(side="top")
    forwarded = cache._hlr_options_for_geometer(options, round_digits=3)
    # Omitted controls select Geometer's Fast detail and Fast Mesh Shadow outline,
    # as Rust's A0 request does; a control the style sets is sent.
    assert "projection_algorithm" not in forwarded and "outline_algorithm" not in forwarded
    shadow = replace(options, outline_algorithm="mesh-shadow")
    assert cache._hlr_options_for_geometer(shadow, round_digits=3)["outline_algorithm"] == (
        "mesh-shadow"
    )
    with pytest.raises(ValueError, match="Use assembly_hlr.fast"):
        replace(options, include_visible=False)
    with pytest.raises(ValueError, match="projection_algorithm must be fast"):
        replace(options, projection_algorithm="exact")


def test_fast_controls_affect_projection_cache_identity() -> None:
    cache = _AssemblyProjectionCache()
    options = _AssemblyProjectionOptions(side="top", fast={"crease_angle_rad": 0.4})
    def key(value: _AssemblyProjectionOptions) -> tuple[object, ...]:
        return cache.build_cache_key(model_hash="model", pose_signature=(), options=value)
    assert key(options) != key(replace(options, fast={"crease_angle_rad": 0.8}))
