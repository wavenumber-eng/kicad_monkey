# design_hierarchy_netlist_and_variants

Load a multi-sheet KiCad 10 hierarchical project with project-level bus aliases
through `KiCadDesign.from_file()`, export both full and schematic-only
(`include_pcb=False`) design JSON, compile a native `.net` netlist and
`KiCadCompiledSchematicGraph`, render per-sheet SVGs, and compare assembly
variant BOMs across `impedance_4layer.kicad_pro`.

## What It Shows

1. Loading a full hierarchical project with `KiCadDesign.from_file()` and reading `KiCadProject.bus_aliases`
2. Exporting design JSON with `KiCadDesign.to_json(include_pcb=False)` vs `include_pcb=True`
3. Generating a native KiCad netlist via `KiCadDesign.to_kicad_netlist_sexpr()` and `KiCadDesign.to_netlist()`
4. Inspecting hierarchical bindings with `build_compiled_schematic_graph()` and `KiCadCompiledSchematicGraph`
5. Rendering every sheet instance via `KiCadDesign.to_schematic_instance_ir()` + `render_ir_to_svg()`
6. Comparing variant-filtered BOM totals using `KiCadPcb.fab(variant=...)`

## Input

```text
examples/assets/projects/bus_hierarchy/project_bus_alias_hierarchy.kicad_pro
examples/assets/projects/impedance_4layer/impedance_4layer.kicad_pro
```

## Run

From the repository root:

```sh
uv run python examples/design_hierarchy_netlist_and_variants/design_hierarchy_netlist_and_variants.py
```

## Output

```text
examples/design_hierarchy_netlist_and_variants/output/design.json
examples/design_hierarchy_netlist_and_variants/output/netlist.net
examples/design_hierarchy_netlist_and_variants/output/sheet_01_project_bus_alias_hierarchy.svg
examples/design_hierarchy_netlist_and_variants/output/sheet_02_MEMBER_SHEET.svg
examples/design_hierarchy_netlist_and_variants/output/hierarchy_and_variants_summary.json
```
