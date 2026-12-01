"""Hello World: scaffold a complete KiCad 10 project with net classes, text vars, and variants."""

from __future__ import annotations

import json
from pathlib import Path

from kicad_monkey import (
    KiCadProject,
    KiCadProjectNetClass,
    KiCadProjectNetSettings,
    TitleBlock,
)

HERE = Path(__file__).resolve().parent
OUT_DIR = HERE / "output"
PROJECT_DIR = OUT_DIR / "hello_project"


def main() -> None:
    PROJECT_DIR.mkdir(parents=True, exist_ok=True)

    # 1. Create a fresh KiCad 10 project scaffold
    project = KiCadProject.create("hello_project", PROJECT_DIR)

    # 2. Configure project-wide text variables (expanded in title blocks & schematics)
    project.set_text_variable("PROJECT_OWNER", "Hardware Team")
    project.set_text_variable("BOARD_REV", "Rev A")
    project.set_text_variable("STACKUP", "4L-FR4-1.6mm")

    # 3. Define controlled-impedance & power net classes
    net_classes = [
        KiCadProjectNetClass(name="Default", track_width=0.20, clearance=0.20, via_diameter=0.60, via_drill=0.30),
        KiCadProjectNetClass(name="RF_50OHM", track_width=0.35, clearance=0.30, via_diameter=0.60, via_drill=0.30),
        KiCadProjectNetClass(
            name="USB_90OHM_DIFF",
            track_width=0.18,
            clearance=0.18,
            diff_pair_width=0.18,
            diff_pair_gap=0.18,
            via_diameter=0.50,
            via_drill=0.25,
        ),
        KiCadProjectNetClass(name="PWR_5V", track_width=0.60, clearance=0.25, via_diameter=0.80, via_drill=0.40),
    ]
    net_settings_raw = {
        "classes": [
            {
                "name": nc.name,
                "track_width": nc.track_width,
                "clearance": nc.clearance,
                "via_diameter": nc.via_diameter,
                "via_drill": nc.via_drill,
                **({"diff_pair_width": nc.diff_pair_width, "diff_pair_gap": nc.diff_pair_gap} if nc.diff_pair_width else {}),
            }
            for nc in net_classes
        ],
        "meta": {"version": 4},
        "netclass_assignments": {
            "RF_ANT": ["RF_50OHM"],
            "USB_DP": ["USB_90OHM_DIFF"],
            "USB_DM": ["USB_90OHM_DIFF"],
            "+5V": ["PWR_5V"],
        },
        "netclass_patterns": [],
    }
    project.raw["net_settings"] = net_settings_raw
    project.net_settings = KiCadProjectNetSettings.from_json_dict(net_settings_raw)

    # 4. Declare assembly variants
    project.add_variant("Production", "Full production assembly")
    project.add_variant("NoDebug", "Production build with debug header omitted")

    # 5. Attach matching blank schematic and PCB, then write the project tree
    project.add_schematic(
        sheet_name="Hello KiCad Project",
        page_size="A4",
        revision="${BOARD_REV}",
        company="${PROJECT_OWNER}",
    )
    pcb = project.add_pcb(page_size="A4")
    pcb.title_block = TitleBlock(title="Hello KiCad Project", rev="${BOARD_REV}", company="${PROJECT_OWNER}")
    project.write_project()

    # 6. Reload and write a concise JSON summary proving clean round-trip
    reloaded = KiCadProject.from_file(PROJECT_DIR / "hello_project.kicad_pro")
    summary = {
        "project": reloaded.name,
        "text_variables": dict(reloaded.text_variables),
        "net_classes": [nc.name for nc in (reloaded.net_settings.classes if reloaded.net_settings else [])],
        "variants": [v.name for v in reloaded.variants],
    }
    (OUT_DIR / "hello_project_summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    print(
        f"Scaffolded {PROJECT_DIR.name}: {len(summary['net_classes'])} net classes, "
        f"{len(summary['text_variables'])} text variables, {len(summary['variants'])} variants"
    )


if __name__ == "__main__":
    main()
