"""L0 tests for KiCad v11 footprint height, exclude_from_sim, and PCB/schematic net_chain models."""

from __future__ import annotations

from kicad_monkey.kicad_footprint import KiCadFootprint
from kicad_monkey.kicad_pcb import KiCadPcb
from kicad_monkey.kicad_pcb_other import NetChain
from kicad_monkey.kicad_sch_net_chain import SchNetChain
from kicad_monkey.kicad_schematic import KiCadSchematic
from kicad_monkey.kicad_variants import collect_footprint_overrides, resolve_footprint


def test_v11_footprint_height_and_exclude_from_sim_pcb_and_standalone() -> None:
    pcb_text = """(kicad_pcb
\t(version 20261031)
\t(generator "pcbnew")
\t(generator_version "10.99")
\t(general (thickness 1.6) (legacy_teardrops no))
\t(paper "A4")
\t(layers (0 "F.Cu" signal) (31 "B.Cu" signal))
\t(setup (pad_to_mask_clearance 0))
\t(net 0 "")
\t(net 1 "NET_A")
\t(net 2 "NET_B")
\t(variants
\t\t(variant (name "SIM_OFF"))
\t\t(variant (name "SIM_ON"))
\t)
\t(footprint "Pkg:TallIC"
\t\t(layer "F.Cu")
\t\t(uuid "00000000-0000-4000-8000-000000000010")
\t\t(at 10 20 0)
\t\t(descr "Tall package")
\t\t(tags "tall ic")
\t\t(height 4.25)
\t\t(property "Reference" "U1" (at 0 -2 0) (layer "F.SilkS") (uuid "00000000-0000-4000-8000-000000000011"))
\t\t(property "Value" "IC1" (at 0 2 0) (layer "F.Fab") (uuid "00000000-0000-4000-8000-000000000012"))
\t\t(attr smd exclude_from_sim)
\t\t(variant (name "SIM_OFF") (dnp yes) (exclude_from_sim yes))
\t\t(variant (name "SIM_ON") (exclude_from_sim no))
\t)
)
"""
    pcb = KiCadPcb.from_string(pcb_text)
    assert len(pcb.footprints) == 1
    fp = pcb.footprints[0]
    assert fp.height == 4.25
    assert fp.is_excluded_from_sim is True
    assert not any(el.name == "height" for el in fp.unknown_elements)

    base = resolve_footprint(fp, None)
    assert base.exclude_from_sim is True
    off = resolve_footprint(fp, "SIM_OFF")
    assert off.dnp is True
    assert off.exclude_from_sim is True
    on = resolve_footprint(fp, "SIM_ON")
    assert on.exclude_from_sim is False

    overrides = list(collect_footprint_overrides(pcb, variant_name="SIM_ON"))
    assert len(overrides) == 1
    assert overrides[0].exclude_from_sim is False

    # set_variant_override supports exclude_from_sim
    fp.set_variant_override("SIM_ON", exclude_from_sim=True)
    assert resolve_footprint(fp, "SIM_ON").exclude_from_sim is True

    # Round-trip preserves height and exclude_from_sim
    rt = KiCadPcb.from_string(pcb.to_string())
    assert rt.footprints[0].height == 4.25
    assert rt.footprints[0].is_excluded_from_sim is True
    assert resolve_footprint(rt.footprints[0], "SIM_ON").exclude_from_sim is True

    # Standalone .kicad_mod
    mod_text = """(footprint "TallIC"
\t(version 20261031)
\t(generator "pcbnew")
\t(generator_version "10.99")
\t(layer "F.Cu")
\t(descr "Tall standalone")
\t(tags "tall")
\t(height 3.5)
\t(attr smd exclude_from_sim)
)
"""
    mod = KiCadFootprint.from_string(mod_text)
    assert mod.height == 3.5
    assert mod.is_excluded_from_sim is True
    assert not any(el.name == "height" for el in mod.unknown_elements)
    mod_rt = KiCadFootprint.from_string(mod.to_string())
    assert mod_rt.height == 3.5
    assert mod_rt.is_excluded_from_sim is True


def test_v11_pcb_net_chains_roundtrip_and_legacy_forms() -> None:
    pcb_text = """(kicad_pcb
\t(version 20261031)
\t(generator "pcbnew")
\t(generator_version "10.99")
\t(general (thickness 1.6) (legacy_teardrops no))
\t(paper "A4")
\t(layers (0 "F.Cu" signal))
\t(setup (pad_to_mask_clearance 0))
\t(net 0 "")
\t(net 1 "SIG_IN")
\t(net 2 "SIG_MID")
\t(net 3 "SIG_OUT")
\t(net_chains
\t\t(net_chain
\t\t\t(name "CHAIN_MAIN")
\t\t\t(members
\t\t\t\t(net "SIG_IN")
\t\t\t\t(net 2)
\t\t\t\t(member (net 3))
\t\t\t)
\t\t\t(terminal_pad "00000000-0000-4000-8000-0000000000a1")
\t\t\t(terminal_pad "00000000-0000-4000-8000-0000000000a2")
\t\t)
\t)
)
"""
    pcb = KiCadPcb.from_string(pcb_text)
    assert len(pcb.net_chains) == 1
    assert not any(el.name == "net_chains" for el in pcb.unknown_elements)
    chain = pcb.net_chains[0]
    assert isinstance(chain, NetChain)
    assert chain.name == "CHAIN_MAIN"
    assert chain.members == ["SIG_IN", "SIG_MID", "SIG_OUT"]
    assert chain.terminal_pads == [
        "00000000-0000-4000-8000-0000000000a1",
        "00000000-0000-4000-8000-0000000000a2",
    ]

    rt = KiCadPcb.from_string(pcb.to_string())
    assert len(rt.net_chains) == 1
    assert rt.net_chains[0] == chain


def test_v11_schematic_net_chains_roundtrip() -> None:
    sch_text = """(kicad_sch
\t(version 20261130)
\t(generator "eeschema")
\t(generator_version "10.99")
\t(uuid "00000000-0000-4000-8000-000000000200")
\t(paper "A4")
\t(lib_symbols)
\t(net_chain "DDR_DQ0"
\t\t(from "U1" "A1")
\t\t(to "U2" "B4")
\t\t(net_class "DDR_50OHM")
\t\t(color 255 128 0 1)
\t\t(nets "DQ0_DRV" "DQ0_TERM")
\t)
\t(sheet_instances (path "/" (page "1")))
)
"""
    sch = KiCadSchematic.from_text(sch_text)
    assert len(sch.net_chains) == 1
    assert sch.unknown_elements == []
    chain = sch.net_chains[0]
    assert isinstance(chain, SchNetChain)
    assert chain.name == "DDR_DQ0"
    assert (chain.from_ref, chain.from_pin) == ("U1", "A1")
    assert (chain.to_ref, chain.to_pin) == ("U2", "B4")
    assert chain.net_class == "DDR_50OHM"
    assert chain.color == (255, 128, 0, 1.0)
    assert chain.nets == ["DQ0_DRV", "DQ0_TERM"]

    rt = KiCadSchematic.from_text(sch.to_text())
    assert len(rt.net_chains) == 1
    assert rt.net_chains[0] == chain
