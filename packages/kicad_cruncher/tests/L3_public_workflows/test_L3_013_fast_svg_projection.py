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


def test_c0_curve_config_defaults_forwarding_and_validation() -> None:
    from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import _curve_projection_controls
    from kicad_cruncher.kicad_cruncher_pcb_svg_config import (
        _PcbSvgConfig,
        default_pcb_svg_config_data,
    )
    from kicad_cruncher.kicad_cruncher_toon_config import default_config

    defaults = default_pcb_svg_config_data()
    global_styles = defaults["global"]["styles"]
    assert global_styles["illustration"]["line_mode"] == "arcs"
    assert global_styles["illustration"]["arc_tolerance_mm"] == 0.005
    assert global_styles["assembly_hlr"]["line_mode"] == "arcs"
    assert global_styles["assembly_hlr"]["arc_tolerance_mm"] == 0.005

    toon = default_config()
    assert toon["global"]["styles"]["illustration"]["line_mode"] == "arcs"
    assert toon["global"]["styles"]["illustration"]["arc_tolerance_mm"] == 0.005

    # Flat style fields forward into Geometer C0 curves payload and affect cache identity.
    cache = _AssemblyProjectionCache()
    controls = _curve_projection_controls({"line_mode": "curves", "arc_tolerance_mm": 0.02})
    assert controls == {"line_mode": "curves", "arc_tolerance_mm": 0.02}
    default_opts = _AssemblyProjectionOptions(side="top")
    custom_opts = _AssemblyProjectionOptions(side="top", curves=controls)
    assert cache._hlr_options_for_geometer(default_opts, round_digits=3)["curves"] == {
        "line_mode": "arcs",
        "arc_tolerance_mm": 0.005,
    }
    assert cache._hlr_options_for_geometer(custom_opts, round_digits=3)["curves"] == {
        "line_mode": "curves",
        "arc_tolerance_mm": 0.02,
    }
    assert cache.build_cache_key(
        model_hash="model", pose_signature=(), options=default_opts
    ) != cache.build_cache_key(
        model_hash="model", pose_signature=(), options=custom_opts
    )

    # Valid global and per-view overrides load cleanly.
    cfg = _PcbSvgConfig.from_dict(
        {
            "schema": "kicad_cruncher.pcb_svg.config.a0",
            "global": {
                "styles": {
                    "illustration": {"line_mode": "lines", "arc_tolerance_mm": 0.01},
                    "assembly_hlr": {"line_mode": "curves", "arc_tolerance_mm": 0.02},
                }
            },
        }
    )
    assert cfg.global_options.styles["illustration"]["line_mode"] == "lines"
    assert cfg.global_options.styles["assembly_hlr"]["arc_tolerance_mm"] == 0.02

    # Invalid values fail eagerly at config load.
    with pytest.raises(ValueError, match="styles.illustration.line_mode"):
        _PcbSvgConfig.from_dict(
            {
                "schema": "kicad_cruncher.pcb_svg.config.a0",
                "global": {"styles": {"illustration": {"line_mode": "splines"}}},
            }
        )
    with pytest.raises(ValueError, match="styles.assembly_hlr.arc_tolerance_mm"):
        _PcbSvgConfig.from_dict(
            {
                "schema": "kicad_cruncher.pcb_svg.config.a0",
                "global": {"styles": {"assembly_hlr": {"arc_tolerance_mm": 0.0}}},
            }
        )
    with pytest.raises(ValueError, match=r"components\.U1\.assembly_hlr\.line_mode"):
        _PcbSvgConfig.from_dict(
            {
                "schema": "kicad_cruncher.pcb_svg.config.a0",
                "components": {"U1": {"assembly_hlr": {"line_mode": "bad"}}},
            }
        )
