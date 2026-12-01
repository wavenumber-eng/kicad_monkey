"""Runnable example: KiCadFabView, virtual fab layers, Gerber/Drill/IPC-2581,
and native KiCad User.* layer baking (vdoc) on the 34-component
``virtual_fab_layers.kicad_pcb`` KiCad 10 board (24 embedded 3D STEP models).
"""

from __future__ import annotations

from pathlib import Path

from kicad_monkey import KiCadPcb
from kicad_monkey.fab import (
    AssemblyDesignatorLayerOptions,
    AssemblyOutlineLayerOptions,
    BakeVirtualLayersOptions,
    CapacitorLayerOptions,
    CutoutLayerOptions,
    DiodeLayerOptions,
    DiodeOverride,
    InductorLayerOptions,
    InductorOverride,
    PadLabelLayerOptions,
    Pin1LayerOptions,
    ResistorLayerOptions,
    VirtualLayerOptions,
)


def main() -> None:
    here = Path(__file__).resolve().parent
    pcb = KiCadPcb.from_file(here / "virtual_fab_layers.kicad_pcb")
    fab = pcb.fab()

    opts = VirtualLayerOptions(
        font_mode="stroke",
        stroke_font="sans_serif",
        dnp_mode="crossout",
        cutouts=CutoutLayerOptions(scope="interior", hatch=True, hatch_pitch_mm=1.0),
        pin1=Pin1LayerOptions(style="dot", knockout=False),
        diodes=DiodeLayerOptions(
            color_mode="shaded",
            overrides={
                "D7": DiodeOverride(anode_pad="1", cathode_pad="3", diode_type="normal"),
                "D10": DiodeOverride(diode_type="schottky"),
            },
        ),
        capacitors=CapacitorLayerOptions(visibility_mode="all", color_mode="shaded"),
        inductors=InductorLayerOptions(
            visibility_mode="all",
            color_mode="shaded",
            overrides={"L2": InductorOverride(polarized=True, polarity_pad="1")},
        ),
        resistors=ResistorLayerOptions(style="zigzag", color_mode="shaded"),
        assembly_outlines=AssemblyOutlineLayerOptions(detail="simple"),
        assembly_designators=AssemblyDesignatorLayerOptions(),
        pad_labels=PadLabelLayerOptions(orientation="pad", knockout=False),
    )

    out_dir = here / "output"
    out_dir.mkdir(parents=True, exist_ok=True)

    # 1. Composite SVG with physical copper + 3D HLR assembly outlines + shaded virtual layers
    fab.to_svg(
        layers=(
            "PROFILE",
            "CUTOUTS",
            "TOP",
            "DRILLS",
            "ASSEMBLY_OUTLINES_TOP",
            "ASSEMBLY_DESIGNATORS_TOP",
            "PIN1_TOP",
            "DIODES_TOP",
            "CAPACITORS_TOP",
            "INDUCTORS_TOP",
            "RESISTORS_TOP",
        ),
        virtual_options=opts,
    ).write(out_dir, overwrite=True)

    # 2. Gerber X2 + Excellon NC Drill + IPC-2581B in memory
    gerbers = fab.to_gerbers(
        virtual_layers=("CUTOUTS", "PIN1_TOP", "DIODES_TOP", "ASSEMBLY_OUTLINES_TOP"),
        profile_cutouts=True,
        virtual_options=opts,
    )
    drills = fab.to_nc_drill()
    ipc = fab.to_ipc2581(virtual_layers=("CUTOUTS", "PIN1_TOP"), virtual_options=opts)
    print(f"Gerbers: {len(gerbers)} files | Drills: {len(drills)} files | IPC-2581: {len(ipc)} file")

    # 3. Bake virtual layers onto native KiCad User.* layers (idempotent Virtual_* groups)
    report = pcb.bake_virtual_layers(
        BakeVirtualLayersOptions(
            layers=("CUTOUTS", "PIN1_TOP", "DIODES_TOP", "ASSEMBLY_OUTLINES_TOP"),
            virtual_options=opts,
        )
    )
    print(f"Baked {sum(r.items_written for r in report.layers)} native KiCad primitives")


if __name__ == "__main__":
    main()
