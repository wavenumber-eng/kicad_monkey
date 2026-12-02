"""L0 tests for KiCad v11 escaped stacked pins, pin-to-pad maps, variant symbol_override, and pin display attrs."""

from __future__ import annotations

from kicad_monkey.kicad_netlist_compiler import compile_sheet_netlist
from kicad_monkey.kicad_pin_maps import (
    expand_stacked_pin_notation,
    format_stacked_pin_display,
    resolve_effective_pad_number,
)
from kicad_monkey.kicad_schematic import KiCadSchematic
from kicad_monkey.kicad_variants import resolve_symbol


def test_v11_escaped_stacked_pin_notation_and_display() -> None:
    expanded, valid = expand_stacked_pin_notation(r"[A\-1,B\,2,C\[3\],D\\4,E\X]")
    assert valid is True
    assert expanded == ["A-1", "B,2", "C[3]", r"D\4", r"E\X"]

    rng, valid_rng = expand_stacked_pin_notation(r"[P\-1-P\-3]")
    assert valid_rng is True
    assert rng == ["P-1", "P-2", "P-3"]

    assert format_stacked_pin_display(r"[A\-1,B\,2]") == "[A-1,B,2]"


def _sample_v11_pin_map_and_variant_schematic() -> str:
    return """(kicad_sch
\t(version 20261130)
\t(generator "eeschema")
\t(uuid "00000000-0000-4000-8000-000000000100")
\t(paper "A4")
\t(lib_symbols
\t\t(symbol "Test:MappedPart"
\t\t\t(in_bom yes)
\t\t\t(on_board yes)
\t\t\t(associated_footprints
\t\t\t\t(footprint "Pkg:QFN8" (map "QFN"))
\t\t\t\t(footprint "Pkg:SOIC8" (map "SOIC"))
\t\t\t)
\t\t\t(pin_maps
\t\t\t\t(pin_map "QFN" (entry "1" "A1") (entry "2" "[4,9]"))
\t\t\t\t(pin_map "SOIC" (entry "1" "10") (entry "2" "20"))
\t\t\t)
\t\t\t(property "Reference" "U" (at 0 0 0))
\t\t\t(property "Value" "MappedPart" (at 0 0 0))
\t\t\t(property "Footprint" "Pkg:QFN8" (at 0 0 0))
\t\t\t(symbol "MappedPart_1_1"
\t\t\t\t(pin passive line (at -5.08 0 0) (length 2.54)
\t\t\t\t\t(number_display first_and_count)
\t\t\t\t\t(stack_icon_on_name yes)
\t\t\t\t\t(name "IN" (effects (font (size 1.27 1.27))))
\t\t\t\t\t(number "1" (effects (font (size 1.27 1.27))))
\t\t\t\t)
\t\t\t\t(pin passive line (at 5.08 0 180) (length 2.54)
\t\t\t\t\t(name "GND" (effects (font (size 1.27 1.27))))
\t\t\t\t\t(number "2" (effects (font (size 1.27 1.27))))
\t\t\t\t)
\t\t\t)
\t\t)
\t\t(symbol "Test:AltPart"
\t\t\t(in_bom yes)
\t\t\t(on_board yes)
\t\t\t(property "Reference" "U" (at 0 0 0))
\t\t\t(property "Value" "AltPart" (at 0 0 0))
\t\t\t(symbol "AltPart_1_1"
\t\t\t\t(pin passive line (at -5.08 0 0) (length 2.54)
\t\t\t\t\t(name "IN" (effects (font (size 1.27 1.27))))
\t\t\t\t\t(number "1" (effects (font (size 1.27 1.27))))
\t\t\t\t)
\t\t\t)
\t\t)
\t)
\t(wire (pts (xy 94.92 100) (xy 90 100)) (stroke (width 0) (type default)))
\t(label "SIG" (at 90 100 0) (effects (font (size 1.27 1.27))))
\t(wire (pts (xy 105.08 100) (xy 110 100)) (stroke (width 0) (type default)))
\t(label "GND_NET" (at 110 100 0) (effects (font (size 1.27 1.27))))
\t(symbol
\t\t(lib_id "Test:MappedPart")
\t\t(at 100 100 0)
\t\t(unit 1)
\t\t(in_bom yes)
\t\t(on_board yes)
\t\t(uuid "00000000-0000-4000-8000-000000000101")
\t\t(property "Reference" "U1" (at 100 95 0))
\t\t(property "Value" "MappedPart" (at 100 105 0))
\t\t(property "Footprint" "Pkg:QFN8" (at 100 108 0))
\t\t(pin "1" (uuid "00000000-0000-4000-8000-000000000111"))
\t\t(pin "2" (uuid "00000000-0000-4000-8000-000000000112"))
\t\t(instances
\t\t\t(project "demo"
\t\t\t\t(path "/00000000-0000-4000-8000-000000000100"
\t\t\t\t\t(reference "U1")
\t\t\t\t\t(unit 1)
\t\t\t\t\t(variant
\t\t\t\t\t\t(name "Alt")
\t\t\t\t\t\t(symbol_override "Test:AltPart")
\t\t\t\t\t\t(pin_map_override (mode named_map) (map "SOIC") (edit "1" "99"))
\t\t\t\t\t)
\t\t\t\t)
\t\t\t)
\t\t)
\t)
)"""


def test_v11_pin_maps_symbol_override_and_pin_display_round_trip() -> None:
    sch = KiCadSchematic.from_text(_sample_v11_pin_map_and_variant_schematic())
    lib_sym = sch.get_lib_symbol("Test:MappedPart")
    assert lib_sym is not None
    assert len(lib_sym.associated_footprints) == 2
    assert len(lib_sym.pin_maps) == 2
    pin1 = lib_sym.subsymbols[0].pins[0]
    assert pin1.number_display == "first_and_count"
    assert pin1.stack_icon_on_name is True

    # Netlist compilation resolves associated_footprints ("Pkg:QFN8" -> map "QFN"):
    # pin "1" -> pad "A1" on SIG; pin "2" -> "[4,9]" -> pads "4" and "9" on GND_NET.
    netlist = compile_sheet_netlist(sch)
    nets_by_name = {
        n.name: [(t.designator, t.pin) for t in n.terminals]
        for n in netlist.nets
    }
    assert ("U1", "A1") in nets_by_name["/SIG"]
    assert ("U1", "4") in nets_by_name["/GND_NET"]
    assert ("U1", "9") in nets_by_name["/GND_NET"]

    # Variant resolution surfaces symbol_override and pin_map_override cleanly.
    sym = sch.symbols[0]
    eff = resolve_symbol(sym, "Alt")
    assert eff.lib_id == "Test:AltPart"
    assert eff.symbol_override == "Test:AltPart"
    assert eff.pin_map_override is not None
    assert eff.pin_map_override.mode == "named_map"
    assert resolve_effective_pad_number(
        "1", lib_sym, "Pkg:QFN8", variant_override=eff.pin_map_override
    ) == "99"
    assert resolve_effective_pad_number(
        "2", lib_sym, "Pkg:QFN8", variant_override=eff.pin_map_override
    ) == "20"

    # Full s-expr round-trip preserves pin_maps, associated_footprints, symbol_override, and number_display.
    reserialized = sch.to_text()
    sch2 = KiCadSchematic.from_text(reserialized)
    lib_sym2 = sch2.get_lib_symbol("Test:MappedPart")
    assert lib_sym2 is not None
    assert len(lib_sym2.pin_maps) == 2
    assert lib_sym2.subsymbols[0].pins[0].number_display == "first_and_count"
    assert resolve_symbol(sch2.symbols[0], "Alt").symbol_override == "Test:AltPart"
