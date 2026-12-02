"""L0 tests for KiCad v11 rule-area variants and spatial propagation (20261113)."""

from __future__ import annotations

from kicad_monkey.kicad_sch_rule_area import SchRuleArea, SchRuleAreaInstance, SchRuleAreaVariant
from kicad_monkey.kicad_schematic import KiCadSchematic
from kicad_monkey.kicad_variants import VariantCatalog, assemble, resolve_symbol


RULE_AREA_SCH = """(kicad_sch
\t(version 20261113)
\t(generator "eeschema")
\t(generator_version "10.99")
\t(uuid "00000000-0000-4000-8000-000000000500")
\t(paper "A4")
\t(lib_symbols
\t\t(symbol "Device:R"
\t\t\t(property "Reference" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
\t\t\t(property "Value" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
\t\t\t(symbol "R_1_1"
\t\t\t\t(rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none)))
\t\t\t)
\t\t)
\t)
\t(rule_area
\t\t(exclude_from_sim no)
\t\t(in_bom yes)
\t\t(on_board yes)
\t\t(dnp no)
\t\t(instances
\t\t\t(project "Demo"
\t\t\t\t(path "/00000000-0000-4000-8000-000000000500"
\t\t\t\t\t(variant (name "NO_RF") (dnp yes) (exclude_from_sim yes) (in_bom no))
\t\t\t\t)
\t\t\t)
\t\t)
\t\t(polyline
\t\t\t(pts (xy 40 40) (xy 70 40) (xy 70 70) (xy 40 70) (xy 40 40))
\t\t\t(stroke (width 0) (type default))
\t\t\t(fill (type none))
\t\t\t(uuid "00000000-0000-4000-8000-000000000501")
\t\t)
\t)
\t(symbol (lib_id "Device:R") (at 55 55 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (uuid "00000000-0000-4000-8000-000000000502")
\t\t(property "Reference" "R_IN" (at 55 50 0) (effects (font (size 1.27 1.27))))
\t\t(property "Value" "50R" (at 55 60 0) (effects (font (size 1.27 1.27))))
\t\t(instances (project "Demo" (path "/00000000-0000-4000-8000-000000000500" (reference "R_IN") (unit 1))))
\t)
\t(symbol (lib_id "Device:R") (at 110 55 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (uuid "00000000-0000-4000-8000-000000000503")
\t\t(property "Reference" "R_OUT" (at 110 50 0) (effects (font (size 1.27 1.27))))
\t\t(property "Value" "10k" (at 110 60 0) (effects (font (size 1.27 1.27))))
\t\t(instances (project "Demo" (path "/00000000-0000-4000-8000-000000000500" (reference "R_OUT") (unit 1))))
\t)
\t(sheet_instances (path "/" (page "1")))
)
"""


def test_v11_rule_area_variants_roundtrip_and_catalog() -> None:
    sch = KiCadSchematic.from_text(RULE_AREA_SCH)
    assert len(sch.rule_areas) == 1
    area = sch.rule_areas[0]
    assert isinstance(area, SchRuleArea)
    assert len(area.instances) == 1
    inst = area.instances[0]
    assert isinstance(inst, SchRuleAreaInstance)
    assert inst.project == "Demo"
    assert inst.path == "/00000000-0000-4000-8000-000000000500"
    assert len(inst.variants) == 1
    var = inst.variants[0]
    assert isinstance(var, SchRuleAreaVariant)
    assert var.name == "NO_RF"
    assert var.dnp is True
    assert var.exclude_from_sim is True
    assert var.in_bom is False
    assert area._unknown_sexp == []

    # Round-trip preserves rule-area instances and variants
    rt = KiCadSchematic.from_text(sch.to_text())
    assert rt.rule_areas[0].instances == area.instances

    # VariantCatalog discovers rule-area variant names
    catalog = VariantCatalog.from_overrides(schematic=sch)
    assert "NO_RF" in catalog


def test_v11_rule_area_variants_spatial_propagation_and_assemble() -> None:
    sch = KiCadSchematic.from_text(RULE_AREA_SCH)
    root_path = "/00000000-0000-4000-8000-000000000500"
    r_in, r_out = sch.symbols[0], sch.symbols[1]

    # Base variant: rule area has dnp=False, exclude_from_sim=False, in_bom=True
    base_in = resolve_symbol(r_in, None, sheet_path=root_path, schematic=sch)
    assert (base_in.dnp, base_in.exclude_from_sim, base_in.in_bom, base_in.on_board) == (
        False,
        False,
        True,
        True,
    )

    # NO_RF variant: symbol inside rule area inherits dnp=True, exclude_from_sim=True, in_bom=False; on_board stays True
    rf_in = resolve_symbol(r_in, "NO_RF", sheet_path=root_path, schematic=sch)
    assert (rf_in.dnp, rf_in.exclude_from_sim, rf_in.in_bom, rf_in.on_board) == (
        True,
        True,
        False,
        True,
    )

    # Symbol outside rule area is untouched under NO_RF
    rf_out = resolve_symbol(r_out, "NO_RF", sheet_path=root_path, schematic=sch)
    assert (rf_out.dnp, rf_out.exclude_from_sim, rf_out.in_bom, rf_out.on_board) == (
        False,
        False,
        True,
        True,
    )

    # assemble() applies rule-area variant propagation automatically
    assembled = {c.reference: c for c in assemble(sch, variant_name="NO_RF")}
    assert assembled["R_IN"].effective_dnp is True
    assert assembled["R_IN"].effective_in_bom is False
    assert assembled["R_IN"].effective_on_board is True
    assert assembled["R_IN"].symbol is not None
    assert assembled["R_IN"].symbol.exclude_from_sim is True

    assert assembled["R_OUT"].effective_dnp is False
    assert assembled["R_OUT"].effective_in_bom is True
