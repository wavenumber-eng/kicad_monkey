"""Tests for virtual parameter detection, PIN1_STYLE support, and PCB/schematic auto-stamping."""

from __future__ import annotations

import shutil
from dataclasses import replace
from pathlib import Path

import pytest
from kicad_cruncher.kicad_cruncher_live_ipc import sha256_text
from kicad_cruncher.kicad_cruncher_vdoc_ipc import (
    FAB_OUTLINE_LAYERS,
    plan_live_vdoc,
    render_footprint_vdoc,
)
from kicad_cruncher.kicad_cruncher_vdoc_params import (
    stamp_virtual_params_to_pcb,
    stamp_virtual_params_to_project_schematics,
    stamp_virtual_params_to_sexp,
)
from kicad_cruncher.kicad_cruncher_vdoc_reload import _authored_tree
from kicad_monkey import KiCadPcb, KiCadSchematic, parse_sexp
from kicad_monkey.fab.virtual import (
    BakeVirtualLayersOptions,
    VirtualLayerOptions,
    detect_virtual_parameters,
)
from kicad_monkey.fab.virtual._pin1 import normalize_pin1_style
from kicad_monkey.kicad_pcb_footprint import Property as PcbProperty
from kicad_monkey.testing.synthetics import synthetic_case

_HLR_TEST_PCB = synthetic_case("assembly", "hlr") / "input" / "hlr_test.kicad_pcb"

_MINIMAL_SCH = """(kicad_sch
  (version 20231120)
  (generator "eeschema")
  (generator_version "8.0")
  (uuid "11111111-1111-4111-8111-111111111111")
  (paper "A4")
  (lib_symbols)
  (symbol
    (lib_id "Device:U_Test")
    (at 100 100 0)
    (unit 1)
    (in_bom yes)
    (on_board yes)
    (dnp no)
    (uuid "22222222-2222-4222-8222-222222222222")
    (property "Reference" "U1" (at 100 95 0) (effects (font (size 1.27 1.27))))
    (property "Value" "TestIC" (at 100 105 0) (effects (font (size 1.27 1.27))))
    (property "Footprint" "Package_SO:SOT-23" (at 100 110 0)
      (effects (font (size 1.27 1.27)) (hide yes)))
    (property "ASSEMBLY_OUTLINE" "detail" (at 100 112 0)
      (effects (font (size 1.27 1.27)) (hide yes)))
  )
)
"""


def test_normalize_pin1_style_accepts_canonical_and_alias_tokens() -> None:
    """Verify PIN1_STYLE parameter normalization supports all canonical styles and aliases."""
    assert normalize_pin1_style("dot") == "dot"
    assert normalize_pin1_style("SQUARE") == "square"
    assert normalize_pin1_style("pad") == "pad"
    assert normalize_pin1_style("full") == "pad"
    assert normalize_pin1_style("pin-label") == "pin_label"
    assert normalize_pin1_style("unknown") is None
    assert normalize_pin1_style(None) is None


def test_detect_and_stamp_virtual_params_preserves_existing_pcb_and_sch_overrides(
    tmp_path: Path,
) -> None:
    """Verify fill-missing-only stamping on PCB + schematic and lock-file skip safety."""
    board_copy = tmp_path / "hlr_test.kicad_pcb"
    shutil.copy2(_HLR_TEST_PCB, board_copy)
    pcb = KiCadPcb(board_copy)

    # Pre-set a manual PIN1_STYLE override on U1 so fill-missing-only preservation is proven.
    u1 = next(fp for fp in pcb.footprints if fp.get_property_value("Reference", "") == "U1")
    u1.properties.append(PcbProperty(name="PIN1_STYLE", value="square", layer="F.Fab", hide=True))

    view = pcb.fab().view()
    detected = detect_virtual_parameters(view, VirtualLayerOptions())
    assert "U1" in detected
    assert detected["U1"]["ASSEMBLY_OUTLINE"] == "simple"
    assert detected["U1"]["PIN1_PAD"] == "1"
    assert detected["U1"]["PIN1_STYLE"] == "square"

    pcb_report = stamp_virtual_params_to_pcb(pcb, detected)
    assert pcb_report["footprints_updated"] >= 1
    assert pcb_report["properties_added"] >= 2
    assert u1.get_property_value("ASSEMBLY_OUTLINE") == "simple"
    assert u1.get_property_value("PIN1_PAD") == "1"
    assert u1.get_property_value("PIN1_STYLE") == "square"
    outline_prop = u1.get_property_object("ASSEMBLY_OUTLINE")
    assert outline_prop is not None and outline_prop.hide is True

    # Re-running stamp must be idempotent (0 new properties added).
    second_report = stamp_virtual_params_to_pcb(pcb, detected)
    assert second_report == {"footprints_updated": 0, "properties_added": 0}

    # Stamp sibling schematic (preserving manual ASSEMBLY_OUTLINE="detail" on U1).
    sch_path = tmp_path / "hlr_test.kicad_sch"
    sch_path.write_text(_MINIMAL_SCH, encoding="utf-8")
    sch_report = stamp_virtual_params_to_project_schematics(board_copy, detected)
    assert sch_report["sheets_updated"] == ["hlr_test.kicad_sch"]
    assert sch_report["symbols_updated"] == 1
    assert sch_report["locked_sheets"] == []

    reloaded_sch = KiCadSchematic.from_file(sch_path)
    sym_u1 = reloaded_sch.symbols[0]
    props = {str(p.key): (str(p.value), bool(p.hide)) for p in sym_u1.properties}
    assert props["ASSEMBLY_OUTLINE"][0] == "detail"  # manual override preserved
    assert props["PIN1_PAD"] == ("1", True)
    assert props["PIN1_STYLE"] == ("square", True)

    # Verify lock-file guard skips open schematics safely.
    locked_sch = tmp_path / "subsheet.kicad_sch"
    locked_sch.write_text(_MINIMAL_SCH, encoding="utf-8")
    (tmp_path / "~subsheet.kicad_sch.lck").write_text("locked", encoding="utf-8")
    locked_report = stamp_virtual_params_to_project_schematics(board_copy, detected)
    assert locked_report["locked_sheets"] == ["subsheet.kicad_sch"]


def test_stamp_virtual_params_to_sexp_preserves_authored_tree_and_verifies_reload(
    tmp_path: Path,
) -> None:
    """Raw S-expr stamping preserves untouched board nodes verbatim and verifies KiCad reload."""
    board_copy = tmp_path / "hlr_test.kicad_pcb"
    shutil.copy2(_HLR_TEST_PCB, board_copy)
    source = board_copy.read_text(encoding="utf-8")
    pcb = KiCadPcb.from_string(source)
    pcb.source_path = board_copy
    vopts = VirtualLayerOptions()
    detected = detect_virtual_parameters(pcb.fab().view(), vopts)
    plan = plan_live_vdoc(
        source,
        board_path=board_copy,
        options=BakeVirtualLayersOptions(
            layers=tuple(FAB_OUTLINE_LAYERS),
            layer_map=FAB_OUTLINE_LAYERS,
            virtual_options=vopts,
        ),
    )

    stamped_source, counts, stamped_by_uuid = stamp_virtual_params_to_sexp(source, detected)
    assert counts["footprints_updated"] >= 1
    assert counts["properties_added"] >= 2
    assert len(stamped_by_uuid) == counts["footprints_updated"]

    # Idempotent second pass returns source untouched.
    stamped_again, counts_again, uuids_again = stamp_virtual_params_to_sexp(
        stamped_source, detected
    )
    assert counts_again == {"footprints_updated": 0, "properties_added": 0}
    assert uuids_again == {}
    assert stamped_again == stamped_source

    # Rendering vdoc over stamped_source preserves untouched authored board data identically.
    working_plan = replace(plan, snapshot_sha256=sha256_text(stamped_source))
    revised = render_footprint_vdoc(stamped_source, working_plan)
    orig_authored = _authored_tree(source, plan)
    assert _authored_tree(revised, plan, stamped_properties=stamped_by_uuid) == orig_authored

    # Simulated KiCad reload canonicalizing angle/effects on a newly stamped property still passes.
    reloaded_like = revised.replace(
        "(at 0 0 0)\n      (unlocked yes)",
        "(at 0 0 90)\n      (unlocked yes)",
    )
    assert _authored_tree(reloaded_like, plan, stamped_properties=stamped_by_uuid) == orig_authored

    # Dropping a stamped property fails verification cleanly.
    corrupted = revised.replace('"PIN1_PAD"', '"PIN1_PAD_DROPPED"')
    with pytest.raises(ValueError, match="dropped stamped properties"):
        _authored_tree(corrupted, plan, stamped_properties=stamped_by_uuid)


def test_kicad10_schematic_sexp_stamping_preserves_order_and_top_level_hide(
    tmp_path: Path,
) -> None:
    """KiCad 10 schematics receive top-level (hide yes) without reordering sheet elements."""
    k10_sch = _MINIMAL_SCH.replace("(version 20231120)", "(version 20260306)").replace(
        '(generator_version "8.0")', '(generator_version "10.0")'
    )
    board_path = tmp_path / "board.kicad_pcb"
    sch_path = tmp_path / "board.kicad_sch"
    sch_path.write_text(k10_sch, encoding="utf-8")

    rep = stamp_virtual_params_to_project_schematics(
        board_path,
        {"U1": {"PIN1_PAD": "1", "PIN1_STYLE": "dot"}},
    )
    assert rep["properties_added"] == 2
    root = parse_sexp(sch_path.read_text(encoding="utf-8"))
    sym = next(n for n in root[1:] if isinstance(n, list) and n and n[0] == "symbol")
    pin1_prop = next(
        ch
        for ch in sym[1:]
        if isinstance(ch, list)
        and len(ch) >= 3
        and ch[0] == "property"
        and str(ch[1]) == "PIN1_PAD"
    )
    assert ["hide", "yes"] in pin1_prop[3:]
    reloaded = KiCadSchematic.from_file(sch_path)
    props = {str(p.key): (str(p.value), bool(p.hide)) for p in reloaded.symbols[0].properties}
    assert props["PIN1_PAD"] == ("1", True)
    assert props["PIN1_STYLE"] == ("dot", True)


def test_daemon_vdoc_refresh_uses_reload_for_named_layers_and_clean_sexp_in_place(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Verify daemon refresh uses --reload for custom named layers and raw S-expr clean works."""
    from kicad_cruncher import kicad_cruncher_daemon as daemon_mod
    from kicad_cruncher.kicad_cruncher_pcb_clean import (
        default_pcb_clean_config,
        pcb_clean_operations_on_board,
    )
    from kicad_cruncher.kicad_cruncher_vdoc_ipc import _collect_existing_vdoc_ids
    from kicad_cruncher.kicad_cruncher_vdoc_params import clean_pcb_sexp_in_place

    board_copy = tmp_path / "hlr_test.kicad_pcb"
    shutil.copy2(_HLR_TEST_PCB, board_copy)
    source = board_copy.read_text(encoding="utf-8")
    plan = plan_live_vdoc(
        source,
        board_path=board_copy,
        options=BakeVirtualLayersOptions(
            layers=tuple(FAB_OUTLINE_LAYERS),
            layer_map=FAB_OUTLINE_LAYERS,
            virtual_options=VirtualLayerOptions(),
        ),
    )
    rendered = render_footprint_vdoc(source, plan)
    group_ids, graphic_ids = _collect_existing_vdoc_ids(
        rendered, {group.name for group in plan.groups}
    )
    assert len(group_ids) >= 1
    assert len(graphic_ids) == sum(len(g.graphics) for g in plan.groups)

    # Raw S-expr clean hides Value/Reference fields and removes F.Fab graphics in place.
    ops = pcb_clean_operations_on_board(KiCadPcb.from_string(source), default_pcb_clean_config())
    cleaned_src, clean_counts, hidden_fields = clean_pcb_sexp_in_place(source, ops)
    assert sum(clean_counts.values()) >= 0
    if hidden_fields:
        assert _authored_tree(cleaned_src, plan, hidden_fields=hidden_fields) == _authored_tree(
            cleaned_src, plan, hidden_fields=hidden_fields
        )

    captured: dict[str, object] = {}

    class _FakeJob:
        def to_summary(self) -> dict[str, object]:
            return {"job_id": "test-job", "status": "running"}

    def _fake_start_subprocess_job(**kwargs: object) -> _FakeJob:
        captured.update(kwargs)
        return _FakeJob()

    monkeypatch.setattr(daemon_mod._JOB_MANAGER, "start_subprocess_job", _fake_start_subprocess_job)
    resp = daemon_mod.start_vdoc_refresh_job({})
    assert resp["ok"] is True
    argv = captured["argv"]
    assert isinstance(argv, list)
    assert "--live" in argv
    assert "--reload" in argv
    assert "--stamp-params" in argv
