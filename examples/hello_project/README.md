# hello_project

Scaffold a complete KiCad 10 project directory (`.kicad_pro`, `.kicad_sch`, and
`.kicad_pcb`) programmatically with `KiCadProject.create()`, configure
controlled-impedance `KiCadProjectNetClass` rules, define project text variables
with `KiCadProject.set_text_variable()`, and register assembly variants via
`KiCadProject.add_variant()`.

## What It Shows

1. Scaffolding a project with `KiCadProject.create()`
2. Adding project-wide text variables via `KiCadProject.set_text_variable()`
3. Defining controlled-impedance `KiCadProjectNetClass` and `KiCadProjectNetSettings` rules
4. Registering named assembly variants via `KiCadProject.add_variant()`
5. Saving companion `KiCadSchematic` and `KiCadPcb` documents and verifying round-trip with `KiCadProject.from_file()`

## Run

From the repository root:

```sh
uv run python examples/hello_project/hello_project.py
```

## Output

```text
examples/hello_project/output/hello_project/hello_project.kicad_pro
examples/hello_project/output/hello_project/hello_project.kicad_sch
examples/hello_project/output/hello_project/hello_project.kicad_pcb
examples/hello_project/output/hello_project_summary.json
```
