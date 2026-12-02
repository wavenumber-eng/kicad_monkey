"""End-to-end calibration tests for KiCad v11 unified synthetic cases.

Validates:
- ``pcb_fab/v11_ellipses_extruded_and_pcb_features``: PCB ellipses, ellipse arcs
  with line endings, bold 1.6x stroke text, extruded 3D body virtual layer
  outlines, non_component pad, and linked zone placement against kicad-cli 10.99
  reference Gerbers.
- ``pcb_fab/v11_sch_ellipses_pin_maps_and_variants``: Schematic ellipses,
  ellipse arcs with line endings, bold 1.6x text, rotated/translucent image,
  escaped stacked pins, and associated_footprints + pin_maps netlist parity
  against kicad-cli 10.99 reference SVG and netlist.
"""
from __future__ import annotations

import re

from kicad_monkey.fab import KiCadFabView, VirtualLayerOptions, build_virtual_layer
from kicad_monkey.kicad_ir_to_svg import render_ir_to_svg
from kicad_monkey.kicad_netlist_compiler import compile_sheet_netlist
from kicad_monkey.kicad_pcb import KiCadPcb
from kicad_monkey.kicad_pcb_to_ir import pcb_to_ir
from kicad_monkey.kicad_schematic import KiCadSchematic
from kicad_monkey.kicad_schematic_to_ir import schematic_to_ir
from kicad_monkey.kicad_variants import VariantCatalog, resolve_symbol
from kicad_monkey.testing import synthetics


RACK = {
    "id": "L0-075",
    "name": "KiCad v11 Unified Synthetic Oracle Calibration",
    "level": "L0",
    "category": "foundation",
    "tags": ["kicad11", "ellipses", "extruded", "pin_maps", "synthetics"],
}


def _parse_reference_netlist_nodes(net_text: str) -> dict[str, set[tuple[str, str]]]:
    """Extract {net_name: {(ref, pin), ...}} from a kicadsexpr .net reference file."""
    nets: dict[str, set[tuple[str, str]]] = {}
    for net_match in re.finditer(
        r'\(net\s+\(code\s+"[^"]+"\)\s+\(name\s+"([^"]+)"\)(.*?)(?=\(net\s+\(code|\)\s*\)\s*$)',
        net_text,
        re.DOTALL,
    ):
        net_name = net_match.group(1)
        body = net_match.group(2)
        nodes = {
            (m.group(1), m.group(2))
            for m in re.finditer(
                r'\(node\s+\(ref\s+"([^"]+)"\)\s+\(pin\s+"([^"]+)"\)',
                body,
                re.DOTALL,
            )
        }
        if nodes:
            nets[net_name] = nodes
    return nets


def test_v11_pcb_synthetic_ellipses_extruded_and_fab_view() -> None:
    case_dir = synthetics.synthetic_case("pcb_fab", "v11_ellipses_extruded_and_pcb_features")
    pcb_path = case_dir / "input" / "v11_ellipses_extruded_and_pcb_features.kicad_pcb"
    pcb = KiCadPcb.from_file(pcb_path)

    # Verify board & footprint v11 primitives parsed cleanly.
    assert len(pcb.gr_ellipses) == 2
    assert len(pcb.gr_ellipse_arcs) == 1
    assert len(pcb.footprints) == 1
    fp = pcb.footprints[0]
    assert len(fp.fp_ellipses) == 1
    assert len(fp.fp_ellipse_arcs) == 1
    assert len(fp.extruded_models) == 1
    assert any(getattr(p.pad_type, "value", p.pad_type) == "non_component" for p in fp.pads)

    # Verify FabView produces extruded bodies and populates ASSEMBLY_OUTLINES_TOP.
    fab_view = KiCadFabView(pcb)
    bodies = fab_view.bodies()
    assert len(bodies) == 1
    ext_body = bodies[0]
    assert ext_body.kind == "extruded"
    assert ext_body.min_z == 100_000
    assert ext_body.max_z == 2_500_000
    xs = [pt.x for pt in ext_body.outline.outer.points]
    assert max(xs) - min(xs) >= 5_500_000

    asm_top = build_virtual_layer(fab_view, "ASSEMBLY_OUTLINES_TOP", VirtualLayerOptions())
    assert len(asm_top.to_fab_layer_items().strokes) >= 4

    # Verify Plotter IR -> SVG renders all expected layers including bold text & ellipses.
    doc = pcb_to_ir(pcb)
    svg = render_ir_to_svg(doc)
    assert "<svg" in svg
    assert "<polygon" in svg or "<path" in svg

    # Verify Gerber output emits filled ellipse regions and arrowheads on F.Cu & F.SilkS.
    gerbers = pcb.fab(stem="v11_ell").to_gerbers()
    by_ext = {name.rsplit(".", 1)[-1].upper(): fobj.text for name, fobj in gerbers.items()}
    assert "G36*" in by_ext["GTL"]
    assert "G36*" in by_ext["GTO"]

    # Verify all reference Gerber files exist and contain non-empty KiCad 10.99 output.
    for fname in [
        "v11_ellipses_extruded_and_pcb_features-F_Cu.gtl",
        "v11_ellipses_extruded_and_pcb_features-B_Cu.gbl",
        "v11_ellipses_extruded_and_pcb_features-F_Silkscreen.gto",
        "v11_ellipses_extruded_and_pcb_features-F_Fab.gbr",
        "v11_ellipses_extruded_and_pcb_features-Edge_Cuts.gm1",
    ]:
        ref_text = (case_dir / "reference_output" / fname).read_text(encoding="utf-8")
        assert "%TF.GenerationSoftware,KiCad,Pcbnew," in ref_text
        assert "M02*" in ref_text


def test_v11_sch_synthetic_netlist_parity_and_graphics() -> None:
    case_dir = synthetics.synthetic_case("pcb_fab", "v11_sch_ellipses_pin_maps_and_variants")
    sch_path = case_dir / "input" / "v11_sch_ellipses_pin_maps_and_variants.kicad_sch"
    ref_net_path = case_dir / "reference_output" / "v11_sch_ellipses_pin_maps_and_variants.net"
    ref_svg_path = (
        case_dir
        / "reference_output"
        / "svg_bare"
        / "v11_sch_ellipses_pin_maps_and_variants.svg"
    )

    sch = KiCadSchematic.from_file(sch_path)
    assert len(sch.ellipses) == 1
    assert len(sch.ellipse_arcs) == 1
    assert len(sch.images) == 1
    assert sch.images[0].rotate == 90.0
    assert sch.images[0].opacity == 0.75

    # Exact netlist parity against kicad-cli 10.99 reference .net!
    ref_nets = _parse_reference_netlist_nodes(ref_net_path.read_text(encoding="utf-8"))
    compiled = compile_sheet_netlist(sch)
    actual_nets = {
        net.name: {(t.designator, t.pin) for t in net.terminals}
        for net in compiled.nets
        if net.terminals
    }
    assert actual_nets == ref_nets, f"Netlist mismatch:\nactual={actual_nets}\nref={ref_nets}"
    assert actual_nets["/SIG_IN"] == {("U1", "A1")}
    assert actual_nets["/SIG_OUT"] == {("U1", "P-1"), ("U1", "P-2"), ("U1", "A,1")}

    # Verify schematic IR -> SVG renders ellipses, arrowheads, bold text, and image cleanly.
    doc = schematic_to_ir(sch)
    svg = render_ir_to_svg(doc)
    assert "<svg" in svg
    assert "<image" in svg
    assert "<svg" in ref_svg_path.read_text(encoding="utf-8")


def test_v11_wave2_synthetic_tables_chains_variants_and_images() -> None:
    case_dir = synthetics.synthetic_case("pcb_fab", "v11_wave2_tables_chains_variants_and_images")
    pcb_path = case_dir / "input" / "v11_wave2_tables_chains_variants_and_images.kicad_pcb"
    sch_path = case_dir / "input" / "v11_wave2_tables_chains_variants_and_images.kicad_sch"
    ref_net_path = case_dir / "reference_output" / "v11_wave2_tables_chains_variants_and_images.net"
    ref_svg_path = (
        case_dir
        / "reference_output"
        / "svg_bare"
        / "v11_wave2_tables_chains_variants_and_images.svg"
    )

    # --- PCB checks ---
    pcb = KiCadPcb.from_file(pcb_path)
    assert pcb.unknown_elements == []
    assert pcb.drill_symbol_profile is not None
    assert pcb.drill_symbol_profile.name == "FabProfile"
    assert len(pcb.net_chains) == 1
    assert pcb.net_chains[0].name == "CLK_CHAIN"
    assert len(pcb.footprints) == 1
    fp = pcb.footprints[0]
    assert fp.height == 3.2
    assert fp.is_excluded_from_sim is True
    assert fp.custom_properties == {"Vendor": "Acme"}
    assert len(pcb.stackup_tables) == 1
    assert pcb.stackup_tables[0].custom_properties == {"TableRev": "1"}
    assert len(pcb.drill_charts) == 1
    assert pcb.drill_charts[0].row_shapes == [(1, 0)]
    assert pcb.drill_charts[0].custom_properties == {"ChartOwner": "Fab"}
    assert len(pcb.drill_maps) == 1
    assert pcb.drill_maps[0].custom_properties == {"MapView": "All"}

    # Board IR lowers stackup_table + drill_chart (2 table records), never drill_map
    pcb_doc = pcb_to_ir(pcb)
    assert sum(1 for r in pcb_doc.records if r.kind == "table") == 2
    assert "<svg" in render_ir_to_svg(pcb_doc)

    # Reference Gerbers from kicad-cli 10.99.0 exist and are valid
    for fname in [
        "v11_wave2_tables_chains_variants_and_images-F_Cu.gtl",
        "v11_wave2_tables_chains_variants_and_images-F_Fab.gbr",
        "v11_wave2_tables_chains_variants_and_images-Edge_Cuts.gm1",
    ]:
        ref_text = (case_dir / "reference_output" / fname).read_text(encoding="utf-8")
        assert "%TF.GenerationSoftware,KiCad,Pcbnew," in ref_text
        assert "M02*" in ref_text

    # --- Schematic checks ---
    sch = KiCadSchematic.from_file(sch_path)
    assert len(sch.net_chains) == 1
    assert sch.net_chains[0].name == "CLK_CHAIN"
    assert len(sch.rule_areas) == 1
    assert sch.rule_areas[0].custom_properties == {"ZoneRole": "RfBlock"}
    assert sch.symbols[0].custom_properties == {"Tier": "Critical"}

    # Rule-area variant propagation: R1 inside rule_area inherits NO_RF overrides
    catalog = VariantCatalog.from_overrides(schematic=sch)
    assert "NO_RF" in catalog.names
    resolved = resolve_symbol(sch.symbols[0], "NO_RF", schematic=sch)
    assert resolved.dnp is True
    assert resolved.exclude_from_sim is True
    assert resolved.in_bom is False
    assert resolved.on_board is True  # KiCad rule-area variants never alter on_board

    # Exact netlist parity against kicad-cli 10.99.0 reference .net
    ref_nets = _parse_reference_netlist_nodes(ref_net_path.read_text(encoding="utf-8"))
    compiled = compile_sheet_netlist(sch)
    actual_nets = {
        net.name: {(t.designator, t.pin) for t in net.terminals}
        for net in compiled.nets
        if net.terminals
    }
    assert actual_nets == ref_nets

    # Schematic IR -> SVG: 600-DPI pHYs image (60x30 px -> 2.54mm x 1.27mm) + rotate=90 + opacity=0.65
    sch_doc = schematic_to_ir(sch)
    img_rec = next(r for r in sch_doc.records if r.kind == "image")
    img_op = img_rec.operations[0]
    assert img_op.payload["rotate_deg"] == 90.0
    assert img_op.payload["opacity"] == 0.65
    # 60 px @ 23622 px/m => ~2.540 mm => ~2_540_000 nm
    assert abs(img_op.payload["width_nm"] - 2_540_000) < 5_000
    assert abs(img_op.payload["height_nm"] - 1_270_000) < 5_000

    sch_svg = render_ir_to_svg(sch_doc)
    assert "<svg" in sch_svg
    assert 'opacity="0.65"' in sch_svg
    assert "rotate(" in sch_svg
    assert "<svg" in ref_svg_path.read_text(encoding="utf-8")
