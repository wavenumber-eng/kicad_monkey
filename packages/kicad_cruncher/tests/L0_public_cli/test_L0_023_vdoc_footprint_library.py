"""Tests for footprint-library (.pretty / .kicad_mod) support in kcr vdoc and kcr pcb clean."""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from kicad_cruncher._cli import main as cli_main
from kicad_monkey import KiCadFootprint


def _make_2pad_footprint(
    name: str,
    *,
    descr: str = "",
    tags: str = "",
    pad1_name: str = "1",
    pad2_name: str = "2",
    model_path: str | None = None,
    extra_fab_clutter: bool = True,
) -> str:
    clutter = ""
    if extra_fab_clutter:
        clutter = (
            '\t(fp_line (start -1.5 -0.8) (end 1.5 -0.8) (stroke (width 0.1) (type solid)) (layer "F.Fab"))\n'
            '\t(fp_line (start 1.5 0.8) (end -1.5 0.8) (stroke (width 0.1) (type solid)) (layer "F.Fab"))\n'
            '\t(fp_text user "${REFERENCE}" (at 0 0) (layer "F.Fab") (effects (font (size 0.5 0.5) (thickness 0.08))))\n'
            '\t(fp_line (start -1 0) (end 1 0) (stroke (width 0.1) (type solid)) (layer "User.4"))\n'
        )
    model_block = ""
    if model_path:
        model_block = (
            f'\t(model "{model_path}"\n'
            '\t\t(offset (xyz 0 0 0))\n'
            '\t\t(scale (xyz 1 1 1))\n'
            '\t\t(rotate (xyz 0 0 0))\n'
            '\t)\n'
        )
    return f"""(footprint "{name}"
\t(version 20241229)
\t(generator "pcbnew")
\t(generator_version "9.0")
\t(layer "F.Cu")
\t(descr "{descr}")
\t(tags "{tags}")
\t(property "Reference" "REF**" (at 0 -1.8) (layer "F.SilkS")
\t\t(effects (font (size 1 1) (thickness 0.15)))
\t)
\t(property "Value" "{name}" (at 0 1.8) (layer "F.Fab")
\t\t(effects (font (size 1 1) (thickness 0.15)))
\t)
\t(attr smd)
\t(fp_line (start -1.6 -0.9) (end 1.6 -0.9) (stroke (width 0.12) (type solid)) (layer "F.SilkS"))
\t(fp_rect (start -2.0 -1.2) (end 2.0 1.2) (stroke (width 0.05) (type solid)) (fill none) (layer "F.CrtYd"))
{clutter}\t(pad "{pad1_name}" smd rect (at -1.2 0) (size 0.9 1.0) (layers "F.Cu" "F.Mask" "F.Paste"))
\t(pad "{pad2_name}" smd rect (at 1.2 0) (size 0.9 1.0) (layers "F.Cu" "F.Mask" "F.Paste"))
{model_block})
"""


def _make_qfn4_footprint(name: str) -> str:
    return f"""(footprint "{name}"
\t(version 20241229)
\t(generator "pcbnew")
\t(layer "F.Cu")
\t(descr "4-pin IC")
\t(property "Reference" "REF**" (at 0 -2.5) (layer "F.SilkS")
\t\t(effects (font (size 1 1) (thickness 0.15)))
\t)
\t(property "Value" "{name}" (at 0 2.5) (layer "F.Fab")
\t\t(effects (font (size 1 1) (thickness 0.15)))
\t)
\t(attr smd)
\t(fp_line (start -1.5 -1.5) (end 1.5 -1.5) (stroke (width 0.1) (type solid)) (layer "F.Fab"))
\t(pad "1" smd rect (at -1.2 -0.6) (size 0.7 0.5) (layers "F.Cu" "F.Mask" "F.Paste"))
\t(pad "2" smd rect (at -1.2 0.6) (size 0.7 0.5) (layers "F.Cu" "F.Mask" "F.Paste"))
\t(pad "3" smd rect (at 1.2 0.6) (size 0.7 0.5) (layers "F.Cu" "F.Mask" "F.Paste"))
\t(pad "4" smd rect (at 1.2 -0.6) (size 0.7 0.5) (layers "F.Cu" "F.Mask" "F.Paste"))
)
"""


def _make_testpoint_footprint(name: str) -> str:
    return f"""(footprint "{name}"
\t(version 20241229)
\t(generator "pcbnew")
\t(layer "F.Cu")
\t(descr "1.0mm SMD test point")
\t(property "Reference" "REF**" (at 0 -1.5) (layer "F.SilkS")
\t\t(effects (font (size 1 1) (thickness 0.15)))
\t)
\t(property "Value" "{name}" (at 0 1.5) (layer "F.Fab")
\t\t(effects (font (size 1 1) (thickness 0.15)))
\t)
\t(attr smd exclude_from_bom exclude_from_pos_files)
\t(pad "1" smd circle (at 0 0) (size 1.0 1.0) (layers "F.Cu" "F.Mask"))
)
"""


def _run_cli(argv: list[str]) -> int:
    with pytest.raises(SystemExit) as excinfo:
        cli_main(argv)
    return int(excinfo.value.code or 0)


def _fp_layers_with_graphics(fp: KiCadFootprint) -> dict[str, int]:
    counts: dict[str, int] = {}
    for attr in ("fp_lines", "fp_arcs", "fp_circles", "fp_polys", "fp_rects"):
        for item in getattr(fp, attr, ()) or ():
            layer = str(getattr(item, "layer", "") or "")
            counts[layer] = counts.get(layer, 0) + 1
    return counts


def test_pcb_clean_supports_pretty_library_dry_run_and_apply(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """kcr pcb clean plans and applies doc-layer cleanup on a .pretty library safely."""
    pretty = tmp_path / "WN.pretty"
    pretty.mkdir()
    mod = pretty / "D_SOD-123.kicad_mod"
    mod.write_text(
        _make_2pad_footprint("D_SOD-123", descr="SOD-123 Diode", tags="diode"),
        encoding="utf-8",
    )
    original = mod.read_text(encoding="utf-8")

    # 1. Dry-run must NOT mutate the file
    assert _run_cli(["--no-color", "pcb", "clean", str(pretty), "--dry-run"]) == 0
    plan = json.loads(capsys.readouterr().out)
    assert plan["board_report"]["scope"] == "footprint_library"
    assert plan["board_report"]["footprint_count"] == 1
    assert plan["board_report"]["total_candidates"] >= 4
    assert mod.read_text(encoding="utf-8") == original

    # 2. Apply removes F.Fab/User.* graphics & ${REFERENCE}, hides Value on F.Fab,
    #    and preserves F.SilkS, F.CrtYd, pads, and Reference on F.SilkS!
    assert _run_cli(["--no-color", "pcb", "clean", str(pretty), "--apply"]) == 0
    applied = json.loads(capsys.readouterr().out)
    assert applied["status"] == "applied"
    assert applied["mutation_report"]["files_modified"] == 1

    cleaned = KiCadFootprint.from_file(mod)
    layers = _fp_layers_with_graphics(cleaned)
    assert "F.Fab" not in layers
    assert "User.4" not in layers
    assert layers.get("F.SilkS", 0) == 1
    assert layers.get("F.CrtYd", 0) == 1
    assert len(cleaned.fp_texts) == 0  # ${REFERENCE} user text removed
    assert len(cleaned.pads) == 2
    ref_prop = next(p for p in cleaned.properties if p.name == "Reference")
    val_prop = next(p for p in cleaned.properties if p.name == "Value")
    assert ref_prop.value == "REF**" and not ref_prop.hide
    assert val_prop.hide is True


def test_vdoc_single_diode_footprint_cleans_and_bakes_fab_and_user_layers(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """kcr vdoc on a single diode .kicad_mod puts outlines on F.Fab, A/K on User.2, diode on User.4."""
    pretty = tmp_path / "WN.pretty"
    pretty.mkdir()
    mod = pretty / "D_SOD-123.kicad_mod"
    mod.write_text(
        _make_2pad_footprint("D_SOD-123", descr="SOD-123", tags="smd"),
        encoding="utf-8",
    )

    rc = _run_cli(["--no-color", "vdoc", str(mod), "--no-backup", "--json"])
    assert rc == 0
    report = json.loads(capsys.readouterr().out)
    assert report["schema"] == "kicad_cruncher.vdoc_footprint_library.a0"
    assert report["summary"]["footprints_processed"] == 1
    assert report["summary"]["files_written"] == 1
    fp_rep = report["footprints"][0]
    assert fp_rep["synthetic_designator"] == "D1"
    assert fp_rep["cleaned"]["total"] >= 4
    assert fp_rep["baked"]["by_layer"].get("ASSEMBLY_OUTLINES_TOP", 0) > 0
    assert fp_rep["baked"]["by_layer"].get("PIN1_TOP", 0) > 0
    assert fp_rep["baked"]["by_layer"].get("DIODES_TOP", 0) > 0

    reloaded = KiCadFootprint.from_file(mod)
    layers = _fp_layers_with_graphics(reloaded)
    assert layers.get("F.Fab", 0) > 0  # Outlines on F.Fab
    assert layers.get("User.2", 0) > 0  # A/K Pin 1 polarity on User.2
    assert layers.get("User.4", 0) > 0  # Diode symbol on User.4
    assert layers.get("F.SilkS", 0) == 1  # Silkscreen untouched
    assert layers.get("F.CrtYd", 0) == 1  # Courtyard untouched
    assert len(reloaded.fp_texts) == 0  # ${REFERENCE} removed
    ref_prop = next(p for p in reloaded.properties if p.name == "Reference")
    val_prop = next(p for p in reloaded.properties if p.name == "Value")
    assert ref_prop.value == "REF**"  # Original REF** preserved!
    assert val_prop.hide is True  # Value on F.Fab hidden!


def test_vdoc_pretty_batch_filter_custom_map_output_and_overrides(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Batch kcr vdoc on .pretty supports mixed part classes, --filter, --map, -o, --dry-run, and overrides."""
    pretty = tmp_path / "Mixed.pretty"
    pretty.mkdir()
    (pretty / "D_SOD-123.kicad_mod").write_text(
        _make_2pad_footprint("D_SOD-123", descr="Schottky Diode"), encoding="utf-8"
    )
    (pretty / "LED_0603.kicad_mod").write_text(
        _make_2pad_footprint("LED_0603", descr="Green LED"), encoding="utf-8"
    )
    (pretty / "CP_Tantalum_A.kicad_mod").write_text(
        _make_2pad_footprint("CP_Tantalum_A", descr="Tantalum polarized capacitor"), encoding="utf-8"
    )
    (pretty / "R_0603.kicad_mod").write_text(
        _make_2pad_footprint("R_0603", descr="0603 Resistor"), encoding="utf-8"
    )
    (pretty / "U_QFN4.kicad_mod").write_text(
        _make_qfn4_footprint("U_QFN4"), encoding="utf-8"
    )
    (pretty / "TP_1mm.kicad_mod").write_text(
        _make_testpoint_footprint("TP_1mm"), encoding="utf-8"
    )
    (pretty / "CustomPart.kicad_mod").write_text(
        _make_2pad_footprint("CustomPart", descr="Generic 2-pin package"), encoding="utf-8"
    )

    out_pretty = tmp_path / "Out.pretty"
    rc = _run_cli(
        [
            "--no-color",
            "vdoc",
            str(pretty),
            "-o",
            str(out_pretty),
            "--map",
            "DIODES=User.7",
            "--map",
            "PIN1=User.8",
            "--json",
        ]
    )
    assert rc == 0
    rep = json.loads(capsys.readouterr().out)
    assert rep["summary"]["footprints_processed"] == 7
    assert rep["summary"]["files_written"] == 7
    assert rep["summary"]["failed"] == 0
    by_name = {f["footprint"]: f for f in rep["footprints"]}

    # Verify smart classification under REF**
    assert by_name["D_SOD-123"]["synthetic_designator"] == "D1"
    assert by_name["D_SOD-123"]["baked"]["by_layer"].get("DIODES_TOP", 0) > 0
    assert by_name["LED_0603"]["synthetic_designator"] == "LED1"
    assert by_name["LED_0603"]["baked"]["by_layer"].get("DIODES_TOP", 0) > 0
    assert by_name["CP_Tantalum_A"]["synthetic_designator"] == "C1"
    assert by_name["CP_Tantalum_A"]["baked"]["by_layer"].get("CAPACITORS_TOP", 0) > 0
    assert by_name["R_0603"]["synthetic_designator"] == "R1"
    assert by_name["R_0603"]["baked"]["by_layer"].get("RESISTORS_TOP", 0) > 0
    assert "PIN1_TOP" not in by_name["R_0603"]["baked"]["by_layer"]  # No bogus Pin 1 dot on R!
    assert by_name["U_QFN4"]["synthetic_designator"] == "U1"
    assert by_name["U_QFN4"]["baked"]["by_layer"].get("PIN1_TOP", 0) > 0
    assert by_name["TP_1mm"]["synthetic_designator"] == "TP1"
    assert by_name["TP_1mm"]["baked"]["by_layer"].get("ASSEMBLY_OUTLINES_TOP", 0) > 0
    assert "PIN1_TOP" not in by_name["TP_1mm"]["baked"]["by_layer"]

    # Verify custom --map landed on User.7 and User.8 in output, while source stayed untouched!
    out_diode = KiCadFootprint.from_file(out_pretty / "D_SOD-123.kicad_mod")
    out_layers = _fp_layers_with_graphics(out_diode)
    assert out_layers.get("F.Fab", 0) > 0
    assert out_layers.get("User.7", 0) > 0
    assert out_layers.get("User.8", 0) > 0
    assert "User.4" not in out_layers
    assert "User.2" not in out_layers

    # Verify --filter + explicit agent overrides (--ref / --diode-type / --cathode-pad)
    override_out = tmp_path / "Override.pretty"
    rc = _run_cli(
        [
            "--no-color",
            "vdoc",
            str(pretty),
            "--filter",
            "Custom*",
            "--ref",
            "D1",
            "--diode-type",
            "tvs",
            "--cathode-pad",
            "1",
            "-o",
            str(override_out),
            "--json",
        ]
    )
    assert rc == 0
    ov = json.loads(capsys.readouterr().out)
    assert ov["summary"]["footprints_processed"] == 1
    assert ov["footprints"][0]["footprint"] == "CustomPart"
    assert ov["footprints"][0]["synthetic_designator"] == "D1"
    assert ov["footprints"][0]["baked"]["by_layer"].get("DIODES_TOP", 0) > 0


def test_vdoc_footprint_no_clean_collision_guard_and_clean_only(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """--no-clean refuses occupied layers without --force; --clean-only cleans without baking."""
    mod = tmp_path / "U_Chip.kicad_mod"
    mod.write_text(_make_qfn4_footprint("U_Chip"), encoding="utf-8")
    before = mod.read_text(encoding="utf-8")

    # --no-clean without --force fails because F.Fab has existing line
    rc = _run_cli(["--no-color", "vdoc", str(mod), "--no-clean", "--json"])
    assert rc == 1
    err_rep = json.loads(capsys.readouterr().out)
    assert err_rep["summary"]["failed"] == 1
    assert "Occupied layer(s)" in err_rep["footprints"][0]["error"]
    assert mod.read_text(encoding="utf-8") == before

    # --clean-only removes F.Fab line without baking new ones
    rc = _run_cli(["--no-color", "vdoc", str(mod), "--clean-only", "--no-backup", "--json"])
    assert rc == 0
    clean_rep = json.loads(capsys.readouterr().out)
    assert clean_rep["summary"]["total_cleaned"] >= 2
    assert clean_rep["summary"]["total_baked_items"] == 0
    reloaded = KiCadFootprint.from_file(mod)
    assert "F.Fab" not in _fp_layers_with_graphics(reloaded)


def test_vdoc_footprint_dry_run_and_user_only_preset(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """--dry-run does not modify disk; --preset user-only routes outlines to User.6."""
    mod = tmp_path / "D_SMA.kicad_mod"
    mod.write_text(_make_2pad_footprint("D_SMA", descr="SMA Diode"), encoding="utf-8")
    original = mod.read_text(encoding="utf-8")

    rc = _run_cli(["--no-color", "vdoc", str(mod), "--preset", "user-only", "--dry-run", "--json"])
    assert rc == 0
    dry = json.loads(capsys.readouterr().out)
    assert dry["dry_run"] is True
    assert dry["layer_map"]["ASSEMBLY_OUTLINES_TOP"] == "User.6"
    assert dry["summary"]["files_written"] == 0
    assert dry["footprints"][0]["baked"]["total"] > 0
    assert mod.read_text(encoding="utf-8") == original


def test_vdoc_footprint_fab_only_bakes_only_assembly_outlines(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """--fab-only / --outlines-only bakes only F.Fab outlines with no diodes, passives, or Pin 1."""
    mod = tmp_path / "D_SOD-123.kicad_mod"
    mod.write_text(_make_2pad_footprint("D_SOD-123", descr="Schottky Diode"), encoding="utf-8")

    rc = _run_cli(["--no-color", "vdoc", str(mod), "--fab-only", "--no-backup", "--json"])
    assert rc == 0
    rep = json.loads(capsys.readouterr().out)
    assert list(rep["layer_map"].keys()) == ["ASSEMBLY_OUTLINES_TOP"]
    assert rep["layer_map"]["ASSEMBLY_OUTLINES_TOP"] == "F.Fab"
    baked = rep["footprints"][0]["baked"]["by_layer"]
    assert baked.get("ASSEMBLY_OUTLINES_TOP", 0) > 0
    assert set(baked.keys()) == {"ASSEMBLY_OUTLINES_TOP"}

    reloaded = KiCadFootprint.from_file(mod)
    layers = _fp_layers_with_graphics(reloaded)
    assert layers.get("F.Fab", 0) > 0
    assert "User.2" not in layers
    assert "User.4" not in layers

    # Combining --fab-only and --layers must fail clearly
    rc_err = _run_cli(["--no-color", "vdoc", str(mod), "--fab-only", "--layers", "DIODES", "--json"])
    assert rc_err == 1
    assert "cannot be combined" in json.loads(capsys.readouterr().out)["error"]


def test_vdoc_footprint_rejects_clear_only_cleanly(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """--clear-only is board-only and must fail explicitly (JSON and human UI) without mutating files."""
    mod = tmp_path / "D_SOD-123.kicad_mod"
    mod.write_text(_make_2pad_footprint("D_SOD-123", descr="Diode"), encoding="utf-8")
    before = mod.read_text(encoding="utf-8")

    # JSON mode
    rc_json = _run_cli(["--no-color", "vdoc", str(mod), "--clear-only", "--json"])
    assert rc_json == 1
    payload = json.loads(capsys.readouterr().out)
    assert "--clear-only" in payload["error"]
    assert "--clean-only" in payload["error"]
    assert mod.read_text(encoding="utf-8") == before

    # Human UI mode
    rc_ui = _run_cli(["--no-color", "vdoc", str(mod), "--clear-only"])
    assert rc_ui == 1
    out = capsys.readouterr()
    combined = (out.out + out.err).lower()
    assert "--clear-only" in combined
    assert "--clean-only" in combined
    assert mod.read_text(encoding="utf-8") == before


def test_vdoc_footprint_legacy_kicad6_ki_description_and_fp_text(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Legacy KiCad 6/7 footprints with ki_description & fp_text reference/value bake without crashing."""
    legacy_mod = tmp_path / "D_Legacy_SOD323.kicad_mod"
    legacy_mod.write_text(
        """(footprint "D_Legacy_SOD323" (version 20221018) (generator pcbnew)
\t(layer "F.Cu")
\t(property "ki_description" "Schottky barrier diode")
\t(fp_text reference "D**" (at 0 -1.5) (layer "F.SilkS")
\t\t(effects (font (size 1 1) (thickness 0.15)))
\t)
\t(fp_text value "D_Legacy_SOD323" (at 0 1.5) (layer "F.Fab")
\t\t(effects (font (size 1 1) (thickness 0.15)))
\t)
\t(fp_text user "${REFERENCE}" (at 0 0) (layer "F.Fab")
\t\t(effects (font (size 0.5 0.5) (thickness 0.08)))
\t)
\t(attr smd)
\t(pad "1" smd rect (at -1.0 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask" "F.Paste"))
\t(pad "2" smd rect (at 1.0 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask" "F.Paste"))
)
""",
        encoding="utf-8",
    )

    rc = _run_cli(["--no-color", "vdoc", str(legacy_mod), "--no-backup", "--json"])
    assert rc == 0
    rep = json.loads(capsys.readouterr().out)
    assert rep["summary"]["failed"] == 0
    fp_rep = rep["footprints"][0]
    assert fp_rep["synthetic_designator"] == "D1"
    assert fp_rep["baked"]["by_layer"].get("ASSEMBLY_OUTLINES_TOP", 0) > 0
    assert fp_rep["baked"]["by_layer"].get("DIODES_TOP", 0) > 0


def test_vdoc_footprint_layers_scopes_map_and_python_api_short_aliases(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """--layers strictly scopes output even when --map names other layers; Python API accepts short aliases."""
    from kicad_monkey.fab.virtual import (
        BakeFootprintVirtualLayersOptions,
        bake_virtual_layers_to_footprint,
    )

    mod = tmp_path / "D_SOD-123.kicad_mod"
    mod.write_text(_make_2pad_footprint("D_SOD-123", descr="Schottky Diode"), encoding="utf-8")

    # CLI: --layers PIN1 --map DIODES=User.7 must bake ONLY PIN1_TOP
    rc = _run_cli(
        [
            "--no-color",
            "vdoc",
            str(mod),
            "--layers",
            "PIN1",
            "--map",
            "DIODES=User.7",
            "--no-backup",
            "--json",
        ]
    )
    assert rc == 0
    rep = json.loads(capsys.readouterr().out)
    assert list(rep["layer_map"].keys()) == ["PIN1_TOP"]
    baked = rep["footprints"][0]["baked"]["by_layer"]
    assert baked.get("PIN1_TOP", 0) > 0
    assert "DIODES_TOP" not in baked
    assert "ASSEMBLY_OUTLINES_TOP" not in baked
    reloaded = KiCadFootprint.from_file(mod)
    layers = _fp_layers_with_graphics(reloaded)
    assert layers.get("User.2", 0) > 0
    assert "User.7" not in layers
    assert "F.Fab" not in layers

    # Direct Python API: short aliases in layer_map work, unknown keys raise ValueError
    fp = KiCadFootprint.from_string(_make_2pad_footprint("D_SOD-123", descr="Diode", extra_fab_clutter=False))
    api_rep = bake_virtual_layers_to_footprint(
        fp,
        BakeFootprintVirtualLayersOptions(
            layers=("DIODES",),
            layer_map={"DIODES": "User.7"},
        ),
    )
    assert api_rep.total_items_written > 0
    assert api_rep.layers[0].kicad_layer == "User.7"
    assert _fp_layers_with_graphics(fp).get("User.7", 0) > 0

    fp2 = KiCadFootprint.from_string(_make_2pad_footprint("D_SOD-123", descr="Diode", extra_fab_clutter=False))
    with pytest.raises(ValueError, match="Unknown virtual layer key"):
        bake_virtual_layers_to_footprint(
            fp2,
            BakeFootprintVirtualLayersOptions(
                layers=("DIODES",),
                layer_map={"NOT_A_REAL_LAYER": "User.7"},
            ),
        )


def test_infer_synthetic_designator_guards_multipin_and_connector_cases() -> None:
    """Multi-pin packages (D-Sub, resistor arrays) and connectors must not misclassify as 2-pad parts."""
    from kicad_monkey.fab.virtual._bake_footprint import _infer_synthetic_designator

    def _make_npad(name: str, npads: int, descr: str = "", ref: str = "REF**") -> KiCadFootprint:
        pads = "\n".join(
            f'\t(pad "{i}" smd rect (at {i * 1.0:.1f} 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask"))'
            for i in range(1, npads + 1)
        )
        return KiCadFootprint.from_string(
            f"""(footprint "{name}"
\t(version 20241229)
\t(generator "pcbnew")
\t(layer "F.Cu")
\t(descr "{descr}")
\t(property "Reference" "{ref}" (at 0 -2) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
\t(property "Value" "{name}" (at 0 2) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
{pads}
)
"""
        )

    assert _infer_synthetic_designator(_make_npad("D-Sub_DB9", 9, descr="9-pin D-Sub")) == "J1"
    assert _infer_synthetic_designator(_make_npad("R_Array_4x0603", 8, descr="4x resistor network")) == "U1"
    assert (
        _infer_synthetic_designator(
            _make_npad("Conn_01x02_Pin", 2, descr="2-pin connector for TVS test")
        )
        == "J1"
    )
    assert _infer_synthetic_designator(_make_npad("USB_C_Receptacle", 16, descr="USB-C")) == "J1"
    assert _infer_synthetic_designator(_make_npad("CustomPkg", 2, ref="D**")) == "D1"
    assert _infer_synthetic_designator(_make_npad("CustomPkg", 2, ref="R**")) == "R1"


def test_vdoc_footprint_output_edge_cases_and_missing_target_json(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """-o Out.pretty for single file writes inside dir; nested/mismatched -o and missing targets fail cleanly."""
    pretty = tmp_path / "Src.pretty"
    pretty.mkdir()
    mod = pretty / "D_SOD-123.kicad_mod"
    mod.write_text(_make_2pad_footprint("D_SOD-123", descr="Diode"), encoding="utf-8")

    # 1. Single .kicad_mod with -o Out.pretty (non-existent .pretty dir) writes Out.pretty/<name>.kicad_mod
    out_pretty = tmp_path / "Out.pretty"
    rc = _run_cli(["--no-color", "vdoc", str(mod), "-o", str(out_pretty), "--json"])
    assert rc == 0
    rep = json.loads(capsys.readouterr().out)
    assert rep["summary"]["files_written"] == 1
    expected_out = out_pretty / "D_SOD-123.kicad_mod"
    assert expected_out.is_file()
    assert Path(rep["footprints"][0]["output"]).resolve() == expected_out.resolve()

    # 2. -o nested inside input .pretty must fail cleanly
    nested_out = pretty / "Nested.pretty"
    rc_nested = _run_cli(["--no-color", "vdoc", str(pretty), "-o", str(nested_out), "--json"])
    assert rc_nested == 1
    assert "nested inside input library" in json.loads(capsys.readouterr().out)["error"].lower()

    # 3. Directory input with -o pointing to an existing file must fail cleanly
    existing_file = tmp_path / "already_a_file.kicad_mod"
    existing_file.write_text("placeholder", encoding="utf-8")
    rc_mismatch = _run_cli(["--no-color", "vdoc", str(pretty), "-o", str(existing_file), "--json"])
    assert rc_mismatch == 1
    assert "exists and is a file" in json.loads(capsys.readouterr().out)["error"].lower()

    # 4. Missing .kicad_mod with --json returns structured JSON error (not plain stderr)
    missing = tmp_path / "DoesNotExist.kicad_mod"
    rc_missing = _run_cli(["--no-color", "vdoc", str(missing), "--json"])
    assert rc_missing == 1
    missing_payload = json.loads(capsys.readouterr().out)
    assert "not found" in missing_payload["error"].lower()


def test_is_footprint_library_target_respects_board_project_priority(tmp_path: Path) -> None:
    """A KiCad project dir containing .kicad_pcb/.kicad_pro plus local.pretty stays a board target."""
    from kicad_cruncher.kicad_cruncher_pcb_clean import is_footprint_library_target

    proj = tmp_path / "MyBoard"
    proj.mkdir()
    local_pretty = proj / "local.pretty"
    local_pretty.mkdir()
    (local_pretty / "D_SOD-123.kicad_mod").write_text(
        _make_2pad_footprint("D_SOD-123"), encoding="utf-8"
    )

    # Without board/project files, directory containing .pretty IS a footprint library target
    assert is_footprint_library_target(proj) is True
    assert is_footprint_library_target(local_pretty) is True

    # Once a .kicad_pcb exists in proj, proj is a board/project target (not a footprint library)
    (proj / "MyBoard.kicad_pcb").write_text("(kicad_pcb (version 20241229))\n", encoding="utf-8")
    assert is_footprint_library_target(proj) is False
    # Directly targeting the .pretty subfolder still works
    assert is_footprint_library_target(local_pretty) is True


def test_vdoc_footprint_model_source_not_evaluated_external_search_and_wrl_warning(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Verify model_source='not_evaluated', --model-search-dir, --embedded-only, and WRL-only warning."""
    pretty = tmp_path / "Models.pretty"
    pretty.mkdir()
    models_dir = tmp_path / "3dmodels"
    models_dir.mkdir()

    # Minimal STEP file (external path lookup succeeds, HLR gracefully falls back if empty geometry)
    step_file = models_dir / "D_Custom.step"
    step_file.write_text(
        "ISO-10303-21;\n"
        "HEADER;\n"
        "FILE_DESCRIPTION(('test'),'2;1');\n"
        "FILE_NAME('D_Custom.step','2026-11-30',(''),(''),'','','');\n"
        "FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n"
        "ENDSEC;\n"
        "DATA;\n"
        "#10=CARTESIAN_POINT('',(0.,0.,0.));\n"
        "ENDSEC;\n"
        "END-ISO-10303-21;\n",
        encoding="utf-8",
    )
    wrl_file = models_dir / "LegacyOnly.wrl"
    wrl_file.write_text("#VRML V2.0 utf8\nShape { geometry Box { size 1 1 1 } }\n", encoding="utf-8")

    step_mod = pretty / "D_WithStep.kicad_mod"
    step_mod.write_text(
        _make_2pad_footprint("D_WithStep", descr="Diode", model_path="D_Custom.step"),
        encoding="utf-8",
    )
    wrl_mod = pretty / "D_WrlOnly.kicad_mod"
    wrl_mod.write_text(
        _make_2pad_footprint("D_WrlOnly", descr="Diode", model_path="LegacyOnly.wrl"),
        encoding="utf-8",
    )

    # 1. When ASSEMBLY_OUTLINES_TOP is NOT requested, model_source must be 'not_evaluated'
    rc_pin1 = _run_cli(["--no-color", "vdoc", str(step_mod), "--layers", "PIN1", "--dry-run", "--json"])
    assert rc_pin1 == 0
    pin1_rep = json.loads(capsys.readouterr().out)
    assert pin1_rep["footprints"][0]["model_source"] == "not_evaluated"

    # 2. With --model-search-dir, external STEP resolves as 'external'
    rc_ext = _run_cli(
        [
            "--no-color",
            "vdoc",
            str(step_mod),
            "--model-search-dir",
            str(models_dir),
            "--dry-run",
            "--json",
        ]
    )
    assert rc_ext == 0
    ext_rep = json.loads(capsys.readouterr().out)
    assert ext_rep["footprints"][0]["model_source"] == "external"

    # 3. With --embedded-only, external STEP is NOT used (reports 'unresolved' + warning)
    rc_emb = _run_cli(
        [
            "--no-color",
            "vdoc",
            str(step_mod),
            "--model-search-dir",
            str(models_dir),
            "--embedded-only",
            "--dry-run",
            "--json",
        ]
    )
    assert rc_emb == 0
    emb_rep = json.loads(capsys.readouterr().out)
    assert emb_rep["footprints"][0]["model_source"] == "unresolved"
    assert emb_rep["footprints"][0]["warnings"]

    # 4. WRL-only model without sibling STEP emits warning and reports 'wrl_only'
    rc_wrl = _run_cli(
        [
            "--no-color",
            "vdoc",
            str(wrl_mod),
            "--model-search-dir",
            str(models_dir),
            "--dry-run",
            "--json",
        ]
    )
    assert rc_wrl == 0
    wrl_rep = json.loads(capsys.readouterr().out)
    assert wrl_rep["footprints"][0]["model_source"] == "wrl_only"
    assert any("wrl" in w.lower() for w in wrl_rep["footprints"][0]["warnings"])


def test_vdoc_footprint_human_ui_backup_and_idempotent_rerun(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Non-JSON human output renders cleanly, creates .bak backup, and re-running is idempotent."""
    mod = tmp_path / "D_SOD-123.kicad_mod"
    original = _make_2pad_footprint("D_SOD-123", descr="Schottky Diode")
    mod.write_text(original, encoding="utf-8")

    # First run without --json and without --no-backup: creates .kicad_mod.bak
    rc1 = _run_cli(["--no-color", "vdoc", str(mod)])
    assert rc1 == 0
    captured = capsys.readouterr()
    ui_text = captured.out + captured.err
    assert "D_SOD-123" in ui_text
    assert "F.Fab" in ui_text
    bak = tmp_path / "D_SOD-123.kicad_mod.bak"
    assert bak.is_file()
    assert bak.read_text(encoding="utf-8") == original

    first_layers = _fp_layers_with_graphics(KiCadFootprint.from_file(mod))

    # Second run (idempotent): cleans previously baked layers and re-bakes exact same item counts
    rc2 = _run_cli(["--no-color", "vdoc", str(mod), "--no-backup", "--json"])
    assert rc2 == 0
    rep2 = json.loads(capsys.readouterr().out)
    assert rep2["summary"]["failed"] == 0
    second_layers = _fp_layers_with_graphics(KiCadFootprint.from_file(mod))
    assert second_layers == first_layers


def test_pcb_clean_pretty_partial_failure_does_not_abort_batch(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A malformed .kicad_mod in a .pretty batch reports partial_failure while still cleaning valid files."""
    pretty = tmp_path / "Partial.pretty"
    pretty.mkdir()
    good = pretty / "D_Good.kicad_mod"
    good.write_text(_make_2pad_footprint("D_Good", descr="Diode"), encoding="utf-8")
    bad = pretty / "Z_Broken.kicad_mod"
    bad.write_text("(footprint \"Z_Broken\" (unclosed", encoding="utf-8")

    rc = _run_cli(["--no-color", "pcb", "clean", str(pretty), "--apply"])
    assert rc == 1
    result = json.loads(capsys.readouterr().out)
    assert result["status"] == "partial_failure"
    assert result["mutation_report"]["files_modified"] == 1
    assert result["mutation_report"]["failed"] == 1
    failed_entries = [e for e in result["mutation_report"]["footprints"] if e["error"]]
    assert len(failed_entries) == 1
    assert "Z_Broken.kicad_mod" in failed_entries[0]["file"]

    # The valid footprint must still have been cleaned
    cleaned_good = KiCadFootprint.from_file(good)
    assert "F.Fab" not in _fp_layers_with_graphics(cleaned_good)
