"""Multi-sheet bus-alias hierarchy, netlist export, compiled graph, and variant BOMs."""

from __future__ import annotations

import json
from pathlib import Path

from kicad_monkey import (
    KiCadDesign,
    KiCadPcb,
    KiCadProject,
    build_compiled_schematic_graph,
    render_ir_to_svg,
)

HERE = Path(__file__).resolve().parent
ASSETS = HERE.parent / "assets" / "projects"
BUS_PROJECT = ASSETS / "bus_hierarchy" / "project_bus_alias_hierarchy.kicad_pro"
IMPEDANCE_PROJECT = ASSETS / "impedance_4layer" / "impedance_4layer.kicad_pro"
OUT_DIR = HERE / "output"


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    # 1. Load the hierarchical bus-alias project with KiCadDesign
    design = KiCadDesign.from_file(BUS_PROJECT)
    bus_aliases = dict(design.project.bus_aliases) if design.project else {}

    # 2. Export hierarchical design JSON
    design_bus_json = design.to_json(include_pcb=False)
    (OUT_DIR / "design.json").write_text(json.dumps(design_bus_json, indent=2) + "\n", encoding="utf-8")

    # 3. Compile native KiCad S-expression netlist and compiled schematic graph
    netlist_sexpr = design.to_kicad_netlist_sexpr()
    (OUT_DIR / "netlist.net").write_text(netlist_sexpr, encoding="utf-8")

    netlist = design.to_netlist()
    graph = build_compiled_schematic_graph(design)

    # 4. Render every hierarchical sheet instance to SVG via Plotter IR
    sheet_svgs: list[str] = []
    for idx, inst in enumerate(design.schematic_instances(), start=1):
        ir_doc = design.to_schematic_instance_ir(inst)
        safe = (inst.sheet_name or f"sheet_{idx}").replace("/", "_").replace(" ", "_")
        svg_name = f"sheet_{idx:02d}_{safe}.svg"
        (OUT_DIR / svg_name).write_text(render_ir_to_svg(ir_doc), encoding="utf-8")
        sheet_svgs.append(svg_name)

    # 5. Compare include_pcb=True vs include_pcb=False and inspect variants on impedance_4layer.kicad_pro
    imp_design = KiCadDesign.from_file(IMPEDANCE_PROJECT)
    imp_design_full = imp_design.to_json(include_pcb=True)
    imp_design_sch_only = imp_design.to_json(include_pcb=False)
    assert "pnp" in imp_design_full and "pnp" not in imp_design_sch_only

    imp_pro = KiCadProject.from_file(IMPEDANCE_PROJECT)
    imp_pcb = KiCadPcb.from_file(IMPEDANCE_PROJECT.with_suffix(".kicad_pcb"))
    variant_boms: dict[str, list[dict[str, object]]] = {}
    for variant_name in [None, *(v.name for v in imp_pro.variants)]:
        key = variant_name or "Default"
        v = imp_pcb.fab(variant=variant_name).view()
        comp_by_id = {c.id: c.designator for c in v.components()}
        variant_boms[key] = [
            {
                "designators": [comp_by_id.get(cid, cid) for cid in line.components],
                "value": line.design_number,
                "footprint": line.part_number,
                "quantity": line.quantity,
            }
            for line in v.bom()
        ]

    summary = {
        "bus_hierarchy": {
            "bus_aliases": bus_aliases,
            "sheet_instances": [
                {"name": inst.sheet_name, "path": inst.sheet_path}
                for inst in design.schematic_instances()
            ],
            "net_count": len(netlist.nets),
            "component_count": len(netlist.components),
            "compiled_graph": {
                "component_occurrences": len(graph.component_occurrences),
                "local_net_occurrences": len(graph.local_net_occurrences),
                "hierarchy_terminal_bindings": len(graph.hierarchy_terminal_bindings),
            },
            "rendered_sheets": sheet_svgs,
        },
        "impedance_4layer_include_pcb": {
            "has_pnp_when_enabled": "pnp" in imp_design_full,
            "has_pnp_when_disabled": "pnp" in imp_design_sch_only,
        },
        "impedance_4layer_variants": {
            name: {"line_count": len(lines), "total_qty": sum(int(l["quantity"]) for l in lines)}
            for name, lines in variant_boms.items()
        },
    }
    (OUT_DIR / "hierarchy_and_variants_summary.json").write_text(
        json.dumps(summary, indent=2) + "\n", encoding="utf-8"
    )

    print(
        f"Compiled bus_hierarchy: {len(bus_aliases)} bus alias(es), "
        f"{len(sheet_svgs)} sheets, {len(netlist.nets)} nets, "
        f"{len(graph.hierarchy_terminal_bindings)} hierarchy binding(s)"
    )
    for vname, vstats in summary["impedance_4layer_variants"].items():
        print(f"  Variant {vname}: {vstats['line_count']} BOM lines ({vstats['total_qty']} parts)")


if __name__ == "__main__":
    main()
