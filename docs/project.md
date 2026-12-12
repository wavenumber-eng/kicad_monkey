# Projects, Variants & Design

`KiCadProject` and `KiCadDesign` tie `.kicad_pro`, hierarchical `.kicad_sch` sheets, `.kicad_pcb` layouts, and assembly variants into a single queryable object.

```python
from kicad_monkey import KiCadDesign, KiCadProject

proj = KiCadProject.from_file("board.kicad_pro")
design = KiCadDesign.from_file("board.kicad_pro")
print("Variants:", [v.name for v in proj.variants])

# Export schematic-only design JSON without loading a lazily attached .kicad_pcb
design.save_json("schematic_only_design.json", include_pcb=False)

# The netlist and the compiled schematic graph from one compile
netlist, graph = design.to_netlist_and_graph()
```

`design.to_netlist()` caches its netlist; call `design.refresh_netlist()` after editing the schematics. `to_netlist_and_graph()` fills the same cache and compiles the design at most once.

## Project Hygiene, Local Libraries & 3D Models (`kcr`)

- [`kcr project create`](cli/commands/project.md) — scaffold a new KiCad project directory.
- [`kcr health`](cli/commands/health.md) — audit local assets, embedded vs external STEP/STP references (`summary.model_reference_kinds` in `project_health.json`), and missing files (`--fail-on-issues`).
- [`kcr project-lib`](cli/commands/project-lib.md) — extract metadata-preserving project-local `.kicad_sym` / `.pretty/*.kicad_mod` libraries with resolvable external STEP/STP models embedded into the library footprints (`--relink-sources` rewrites schematic/PCB library links).
- [`kcr megamaid`](cli/commands/megamaid.md) — produce a non-destructive dissection bundle (libraries, decoded embedded assets, design JSON, netlists, schematic/PCB SVGs) without modifying source project files.

For making boards self-contained for headless 3D HLR and Toon rendering, see [Embedding 3D STEP Models](pcb.md#embedding-3d-step-models).
