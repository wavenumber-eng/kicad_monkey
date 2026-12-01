+++
type = "requirement"
id = "design-req-001-agent-compiled-graph-linkage"
domain = "design"
status = "implemented"
title = "Design review exposes occurrence-scoped compiled-graph navigation"
created = "2026-08-09"
issue_refs = ["wavenumber-eng/kicad_monkey#49"]
design_refs = [
  "docs/design/cli/design.html",
  "docs/design/cli/megamaid.html",
  "docs/design/api/index.html",
]

[[verification_refs]]
kind = "local_file"
target = "tests/L3_public_workflows/test_L3_001_design_workflow.py"

[[verification_refs]]
kind = "local_file"
target = "tests/L3_public_workflows/test_L3_006_megamaid_workflow.py"
+++

# DESIGN-REQ-001: Agent Compiled-Graph Linkage

Updated for Design B0 (Appz #726); originally released in `2026.8.10`.

The `design`, `design-review`, and `dr` commands write the governed Design B0
and its exact `compiled_schematic_graph` realization as a standalone artifact.
The sole compiled netlist owns electrical membership. Source-specific Monkey
payloads remain distinctly named source evidence, not another generic authority.

Each schematic SVG points to a drawing companion with an actual IR2D scene,
B0 graphical bindings, validated final-SVG correspondence and coverage issues.
Every advertised drawable selector must resolve in its owning scene, then to
one unique final SVG element. Missing projection coverage is explicit; complete
source drawings remain visible. The manifest records B0 version, netlist
reference, counts, drawing artifacts and page ownership. `--no-indexes` only
changes the optional source-sidecar indexes.

Megamaid reuses this writer under `design_review/` and advertises the nested
graph from its top manifest. It does not emit a second semantic graph.

An artifact consumer must traverse an SVG element through its actual scene
binding to bodies, contacts, islands, compiled terminal/net membership and
hierarchy, then back to the owning page drawing. No join may depend on names,
source UUID reuse, displayed text, list position, DOM order or geometry.
