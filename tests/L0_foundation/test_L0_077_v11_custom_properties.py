"""L0 tests for KiCad v11 (20260831 / 20261015 / 20261106) custom_property across PCB, FP, SCH, SYM."""

from __future__ import annotations

from kicad_monkey.kicad_footprint import KiCadFootprint
from kicad_monkey.kicad_pcb import KiCadPcb
from kicad_monkey.kicad_schematic import KiCadSchematic
from kicad_monkey.kicad_symbol_lib import KiCadSymbolLib


def test_v11_custom_properties_pcb_and_footprint_roundtrip() -> None:
    pcb_text = """(kicad_pcb
\t(version 20261031)
\t(generator "pcbnew")
\t(generator_version "10.99")
\t(general (thickness 1.6) (legacy_teardrops no))
\t(paper "A4")
\t(layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user) (49 "F.Fab" user))
\t(setup (pad_to_mask_clearance 0))
\t(net 0 "")
\t(net 1 "SIG")
\t(footprint "Pkg:CustomProps"
\t\t(layer "F.Cu")
\t\t(uuid "00000000-0000-4000-8000-000000000100")
\t\t(at 10 20 0)
\t\t(custom_property "ZKey" "Last")
\t\t(custom_property "AKey" "First")
\t\t(property "Reference" "U1" (at 0 0 0) (layer "F.SilkS") (uuid "00000000-0000-4000-8000-000000000101")
\t\t\t(custom_property "FieldMeta" "RefTag")
\t\t)
\t\t(fp_line (start -1 0) (end 1 0) (stroke (width 0.1) (type solid)) (layer "F.SilkS") (uuid "00000000-0000-4000-8000-000000000102")
\t\t\t(custom_property "OutlineRole" "Body")
\t\t)
\t\t(pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 1 "SIG") (uuid "00000000-0000-4000-8000-000000000103")
\t\t\t(custom_property "PadGroup" "RF")
\t\t)
\t)
\t(segment (start 0 0) (end 5 0) (width 0.2) (layer "F.Cu") (net 1) (uuid "00000000-0000-4000-8000-000000000104")
\t\t(custom_property "Impedance" "50ohm")
\t)
\t(via (at 5 0) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1) (uuid "00000000-0000-4000-8000-000000000105")
\t\t(custom_property "ViaKind" "Stitch")
\t)
\t(gr_rect (start 0 0) (end 2 2) (stroke (width 0.1) (type solid)) (layer "F.Fab") (uuid "00000000-0000-4000-8000-000000000106")
\t\t(custom_property "Note" "Fiducial")
\t)
\t(group "G1" (uuid "00000000-0000-4000-8000-000000000107") (members "00000000-0000-4000-8000-000000000104")
\t\t(custom_property "Owner" "Layout")
\t)
\t(generated (id 00000000-0000-4000-8000-000000000108) (type tuning_pattern) (name "TP1") (layer "F.Cu")
\t\t(custom_property "TuneTarget" "100mm")
\t\t(members 00000000-0000-4000-8000-000000000104)
\t)
)
"""
    pcb = KiCadPcb.from_string(pcb_text)
    fp = pcb.footprints[0]
    assert fp.custom_properties == {"ZKey": "Last", "AKey": "First"}
    assert not any(el.name == "custom_property" for el in fp.unknown_elements)
    assert fp.properties[0].custom_properties == {"FieldMeta": "RefTag"}
    assert fp.fp_lines[0].custom_properties == {"OutlineRole": "Body"}
    assert fp.pads[0].custom_properties == {"PadGroup": "RF"}
    assert pcb.segments[0].custom_properties == {"Impedance": "50ohm"}
    assert pcb.vias[0].custom_properties == {"ViaKind": "Stitch"}
    assert pcb.gr_rects[0].custom_properties == {"Note": "Fiducial"}
    assert pcb.groups[0].custom_properties == {"Owner": "Layout"}

    gen = pcb.generated_items[0]
    assert gen.custom_properties == {"TuneTarget": "100mm"}
    assert not any(p.name == "custom_property" for p in gen.properties)

    # Lexicographic emit order and lossless round-trip
    rendered = pcb.to_string()
    assert rendered.index('(custom_property "AKey" "First")') < rendered.index('(custom_property "ZKey" "Last")')
    rt = KiCadPcb.from_string(rendered)
    assert rt.footprints[0].custom_properties == {"AKey": "First", "ZKey": "Last"}
    assert rt.footprints[0].pads[0].custom_properties == {"PadGroup": "RF"}
    assert rt.segments[0].custom_properties == {"Impedance": "50ohm"}
    assert rt.generated_items[0].custom_properties == {"TuneTarget": "100mm"}

    # Standalone .kicad_mod
    mod_text = """(footprint "StandaloneProps"
\t(version 20261031)
\t(generator "pcbnew")
\t(layer "F.Cu")
\t(custom_property "PkgFamily" "QFN")
\t(pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (custom_property "PinRole" "Thermal"))
)
"""
    mod = KiCadFootprint.from_string(mod_text)
    assert mod.custom_properties == {"PkgFamily": "QFN"}
    assert not any(el.name == "custom_property" for el in mod.unknown_elements)
    assert mod.pads[0].custom_properties == {"PinRole": "Thermal"}
    mod_rt = KiCadFootprint.from_string(mod.to_string())
    assert mod_rt.custom_properties == {"PkgFamily": "QFN"}
    assert mod_rt.pads[0].custom_properties == {"PinRole": "Thermal"}


def test_v11_custom_properties_schematic_and_symbol_lib_roundtrip() -> None:
    sch_text = """(kicad_sch
\t(version 20261130)
\t(generator "eeschema")
\t(generator_version "10.99")
\t(uuid "00000000-0000-4000-8000-000000000200")
\t(paper "A4")
\t(lib_symbols
\t\t(symbol "Test:Part"
\t\t\t(property "Reference" "U" (at 0 0 0) (custom_property "LibPropMeta" "Yes"))
\t\t\t(symbol "Part_1_1"
\t\t\t\t(rectangle (start -2 -2) (end 2 2) (stroke (width 0) (type default)) (fill (type none))
\t\t\t\t\t(custom_property "BodyTag" "Main")
\t\t\t\t)
\t\t\t\t(pin passive line (at -4 0 0) (length 2)
\t\t\t\t\t(name "IN" (effects (font (size 1.27 1.27))))
\t\t\t\t\t(number "1" (effects (font (size 1.27 1.27))))
\t\t\t\t\t(custom_property "PinMeta" "Analog")
\t\t\t\t)
\t\t\t)
\t\t)
\t)
\t(wire (pts (xy 0 0) (xy 10 0)) (stroke (width 0) (type default)) (uuid "00000000-0000-4000-8000-000000000201")
\t\t(custom_property "WireClass" "Sense")
\t)
\t(label "NET1" (at 5 0 0) (effects (font (size 1.27 1.27))) (uuid "00000000-0000-4000-8000-000000000202")
\t\t(custom_property "LabelTag" "Check")
\t)
\t(rectangle (start 20 20) (end 40 30) (stroke (width 0) (type default)) (fill (type none)) (uuid "00000000-0000-4000-8000-000000000203")
\t\t(custom_property "BoxTag" "Notes")
\t)
\t(rule_area
\t\t(exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no)
\t\t(polyline (pts (xy 0 0) (xy 10 0) (xy 10 10) (xy 0 0)) (stroke (width 0) (type default)) (fill (type none)) (uuid "00000000-0000-4000-8000-000000000204"))
\t\t(custom_property "AreaTag" "PowerZone")
\t)
\t(table
\t\t(uuid "00000000-0000-4000-8000-000000000205")
\t\t(custom_property "TableTag" "RevHistory")
\t\t(cells
\t\t\t(table_cell "R1" (at 0 0 0) (size 10 5) (span 1 1) (uuid "00000000-0000-4000-8000-000000000206")
\t\t\t\t(custom_property "CellTag" "Header")
\t\t\t)
\t\t)
\t)
\t(sheet (at 50 50) (size 20 10) (uuid "00000000-0000-4000-8000-000000000207")
\t\t(property "Sheetname" "Sub" (at 50 49 0) (custom_property "SheetPropMeta" "SP"))
\t\t(property "Sheetfile" "sub.kicad_sch" (at 50 61 0))
\t\t(pin "IO" input (at 50 55 180) (uuid "00000000-0000-4000-8000-000000000208")
\t\t\t(custom_property "SheetPinMeta" "BusBit")
\t\t)
\t\t(custom_property "SheetMeta" "PowerBlock")
\t)
\t(symbol (lib_id "Test:Part") (at 80 50 0) (unit 1) (uuid "00000000-0000-4000-8000-000000000209")
\t\t(property "Reference" "U1" (at 80 45 0) (custom_property "PlacedPropMeta" "Ref"))
\t\t(pin "1" (uuid "00000000-0000-4000-8000-00000000020a")
\t\t\t(custom_property "PlacedPinMeta" "TestPoint")
\t\t)
\t\t(custom_property "SymMeta" "Critical")
\t)
\t(sheet_instances (path "/" (page "1")))
)
"""
    sch = KiCadSchematic.from_text(sch_text)
    assert sch.lib_symbols[0].properties[0].custom_properties == {"LibPropMeta": "Yes"}
    assert sch.lib_symbols[0].subsymbols[0].rectangles[0].custom_properties == {"BodyTag": "Main"}
    assert sch.lib_symbols[0].subsymbols[0].pins[0].custom_properties == {"PinMeta": "Analog"}
    assert sch.wires[0].custom_properties == {"WireClass": "Sense"}
    assert sch.labels[0].custom_properties == {"LabelTag": "Check"}
    assert sch.rectangles[0].custom_properties == {"BoxTag": "Notes"}
    assert sch.rule_areas[0].custom_properties == {"AreaTag": "PowerZone"}
    assert sch.tables[0].custom_properties == {"TableTag": "RevHistory"}
    assert sch.tables[0].cells[0].custom_properties == {"CellTag": "Header"}
    assert sch.sheets[0].custom_properties == {"SheetMeta": "PowerBlock"}
    assert sch.sheets[0].properties[0].custom_properties == {"SheetPropMeta": "SP"}
    assert sch.sheets[0].pins[0].custom_properties == {"SheetPinMeta": "BusBit"}
    assert sch.symbols[0].custom_properties == {"SymMeta": "Critical"}
    assert sch.symbols[0].properties[0].custom_properties == {"PlacedPropMeta": "Ref"}
    assert sch.symbols[0].pins[0].custom_properties == {"PlacedPinMeta": "TestPoint"}

    # Mutate table custom_property and confirm round-trip (verifies SchTable no longer returns stale _raw_sexp)
    sch.tables[0].custom_properties["NewKey"] = "Added"
    sch.tables[0].cells[0].custom_properties["CellAdded"] = "Yes"
    rt = KiCadSchematic.from_text(sch.to_text())
    assert rt.tables[0].custom_properties == {"TableTag": "RevHistory", "NewKey": "Added"}
    assert rt.tables[0].cells[0].custom_properties == {"CellTag": "Header", "CellAdded": "Yes"}
    assert rt.symbols[0].pins[0].custom_properties == {"PlacedPinMeta": "TestPoint"}
    assert rt.sheets[0].pins[0].custom_properties == {"SheetPinMeta": "BusBit"}

    # Standalone .kicad_sym
    sym_text = """(kicad_symbol_lib
\t(version 20261130)
\t(generator "kicad_symbol_editor")
\t(symbol "Demo"
\t\t(property "Reference" "U" (at 0 0 0) (custom_property "PropKey" "PropVal"))
\t\t(symbol "Demo_1_1"
\t\t\t(circle (center 0 0) (radius 1) (stroke (width 0) (type default)) (fill (type none))
\t\t\t\t(custom_property "ShapeKey" "CircleVal")
\t\t\t)
\t\t\t(pin passive line (at 0 0 0) (length 2.54)
\t\t\t\t(name "A" (effects (font (size 1.27 1.27))))
\t\t\t\t(number "1" (effects (font (size 1.27 1.27))))
\t\t\t\t(custom_property "PinKey" "PinVal")
\t\t\t)
\t\t)
\t)
)
"""
    lib = KiCadSymbolLib.from_text(sym_text)
    sym = lib.symbols[0]
    assert sym.properties[0].custom_properties == {"PropKey": "PropVal"}
    assert sym.subsymbols[0].circles[0].custom_properties == {"ShapeKey": "CircleVal"}
    assert sym.subsymbols[0].pins[0].custom_properties == {"PinKey": "PinVal"}
    lib_rt = KiCadSymbolLib.from_text(lib.to_text())
    assert lib_rt.symbols[0].subsymbols[0].pins[0].custom_properties == {"PinKey": "PinVal"}
