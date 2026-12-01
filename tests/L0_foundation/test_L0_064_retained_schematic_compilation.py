"""Native-only precursor; ordinary core Cargo tests own these properties."""

RACK = {
    "id": "L0_064",
    "title": "Retained Native Schematic Compilation",
    "purpose": {
        "checks": "Full off-board membership, exact source and wire joins, pin-specific no-connect intent, cross-page multipart admission, hidden-power naming provenance and occurrence-aware native page Plotter source bindings.",
        "because": "Generic Design import needs exact retained provider facts without recompiling or reconstructing physical ownership from display names.",
    },
    "concerns": ["schematic", "compiler", "source", "netlist", "plotter"],
    "resources": [],
    "implementations": {
        "rust": {
            "status": "implemented",
            "test": "src/rs/kicad-monkey-core/tests/retained_schematic_compilation.rs",
            "code": [
                {
                    "file": "src/rs/kicad-monkey-core/src/schematic_compilation.rs",
                    "module": "schematic_compilation",
                    "function": "KiCadSchematicCompilation::build",
                },
                {
                    "file": "src/rs/kicad-monkey-core/src/schematic_compilation/page_plot.rs",
                    "module": "schematic_compilation::page_plot",
                    "function": "KiCadSchematicCompilation::page_plot",
                },
            ],
        },
    },
    "test_case_type": "property",
}
