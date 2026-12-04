"""Hello World: author a KiCad 10 schematic from scratch and render it to SVG."""

from __future__ import annotations

import uuid
from pathlib import Path

from kicad_monkey import (
    Effects,
    Font,
    KiCadSchematic,
    SchJunction,
    SchLabel,
    SchWire,
    TitleBlock,
    render_ir_to_svg,
    schematic_to_ir,
)
from kicad_monkey.kicad_sch_text import SchText

HERE = Path(__file__).resolve().parent
OUT_DIR = HERE / "output"


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    # 1. Create a fresh schematic sheet with a valid UUID and title block metadata
    sch = KiCadSchematic()
    sch.uuid = str(uuid.uuid5(uuid.NAMESPACE_URL, "https://wavenumber.engineering/kicad-monkey/hello-schematic"))
    sch.title_block = TitleBlock(
        title="Hello KiCad Schematic",
        date="2026-12-01",
        rev="1.0",
        company="kicad-monkey",
    )

    # 2. Add a banner note
    sch.texts.append(
        SchText(
            text="Hello from kicad-monkey!",
            at_x=63.5,
            at_y=45.72,
            effects=Effects(font=Font(size_x=2.54, size_y=2.54, bold=True)),
        )
    )

    # 3. Draw a clean power T-junction rail (VCC_3V3) plus separate signal & GND rails
    sch.wires.extend(
        [
            # VCC_3V3 main bus + branch tapped with a junction
            SchWire(points=[(63.5, 63.5), (127.0, 63.5)]),
            SchWire(points=[(95.25, 63.5), (95.25, 76.2)]),
            # Separate analog reference signal wire
            SchWire(points=[(63.5, 86.36), (127.0, 86.36)]),
            # Ground return rail
            SchWire(points=[(63.5, 99.06), (127.0, 99.06)]),
        ]
    )
    sch.junctions.append(SchJunction(at_x=95.25, at_y=63.5))
    sch.labels.extend(
        [
            SchLabel(text="VCC_3V3", at_x=68.58, at_y=63.5),
            SchLabel(text="ADC_VREF", at_x=68.58, at_y=86.36),
            SchLabel(text="GND", at_x=68.58, at_y=99.06),
        ]
    )

    # 4. Save .kicad_sch and render through Plotter IR to SVG
    sch_path = OUT_DIR / "hello_schematic.kicad_sch"
    sch.save(sch_path)

    ir_doc = schematic_to_ir(sch, source_path=str(sch_path))
    svg_text = render_ir_to_svg(ir_doc)
    svg_path = OUT_DIR / "hello_schematic.svg"
    svg_path.write_text(svg_text, encoding="utf-8")

    print(
        f"Created {sch_path.name}: {len(sch.wires)} wires, {len(sch.labels)} labels, "
        f"{len(sch.junctions)} junction, {len(ir_doc.records)} Plotter IR records -> {svg_path.name}"
    )


if __name__ == "__main__":
    main()
