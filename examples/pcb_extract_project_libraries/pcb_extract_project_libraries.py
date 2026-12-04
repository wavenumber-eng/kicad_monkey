"""Extract project-local .pretty footprints & .kicad_sym symbols, write lib tables, and render SVGs."""

from __future__ import annotations

import json
from pathlib import Path

from kicad_monkey import (
    KiCadFootprint,
    KiCadLibraryTable,
    KiCadLibraryTableEntry,
    KiCadLibraryTableKind,
    KiCadSvgRenderOptions,
    KiCadSymbolLib,
)
from kicad_monkey.kicad_library_extraction import (
    extract_footprints,
    extract_symbols,
    write_pretty_library,
)

HERE = Path(__file__).resolve().parent
PROJECT_FILE = HERE.parent / "assets" / "projects" / "hlr_sot23" / "hlr_test.kicad_pro"
OUT_DIR = HERE / "output"
PRETTY_DIR = OUT_DIR / "hlr_local.pretty"
SYM_LIB_PATH = OUT_DIR / "hlr_local.kicad_sym"

_PAPER_FP_COLORS: dict[str, str] = {
    "F.Cu": "#C83434",
    "F.SilkS": "#0F172A",
    "F.Fab": "#0284C7",
    "F.CrtYd": "#7C3AED",
}

_DARK_FP_COLORS: dict[str, str] = {
    "F.Cu": "#F87171",
    "F.SilkS": "#F8FAFC",
    "F.Fab": "#38BDF8",
    "F.CrtYd": "#C4B5FD",
}


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    # 1. Extract project footprints (preserving embedded 3D STEP payloads) into a .pretty folder
    fp_records = extract_footprints(PROJECT_FILE, embed_models=True)
    written_mods = write_pretty_library(fp_records, PRETTY_DIR, overwrite=True)

    # 2. Extract project symbols into a standalone .kicad_sym library
    sym_records = extract_symbols(PROJECT_FILE)
    sym_lib = KiCadSymbolLib()
    for rec in sym_records:
        sym_lib.add_symbol(rec.symbol)
    sym_lib.save(SYM_LIB_PATH)

    # 3. Generate project-local fp-lib-table and sym-lib-table files
    fp_table = KiCadLibraryTable(
        kind=KiCadLibraryTableKind.FOOTPRINT,
        entries=[
            KiCadLibraryTableEntry(
                name="hlr_local",
                uri="${KIPRJMOD}/hlr_local.pretty",
                descr="Project-local extracted footprints with embedded STEP models",
            )
        ],
    )
    fp_table.write(OUT_DIR / "fp-lib-table")

    sym_table = KiCadLibraryTable(
        kind=KiCadLibraryTableKind.SYMBOL,
        entries=[
            KiCadLibraryTableEntry(
                name="hlr_local",
                uri="${KIPRJMOD}/hlr_local.kicad_sym",
                descr="Project-local extracted symbols",
            )
        ],
    )
    sym_table.write(OUT_DIR / "sym-lib-table")

    # 4. Render SVG previews of extracted footprint (Paper + Dark) and extracted symbol(s)
    preview_files: list[str] = []
    if written_mods:
        fp = KiCadFootprint.from_file(written_mods[0])
        fp_paper = fp.to_svg(
            fill="#334155",
            stroke="#334155",
            black_and_white=False,
            options=KiCadSvgRenderOptions(
                background_color="#FFFFFF",
                layer_colors=_PAPER_FP_COLORS,
            ),
        )
        fp_dark = fp.to_svg(
            fill="#CBD5E1",
            stroke="#CBD5E1",
            black_and_white=False,
            options=KiCadSvgRenderOptions(
                background_color="#11161D",
                layer_colors=_DARK_FP_COLORS,
            ),
        )
        (OUT_DIR / f"footprint_{written_mods[0].stem}.svg").write_text(fp_paper, encoding="utf-8")
        (OUT_DIR / f"footprint_{written_mods[0].stem}_dark.svg").write_text(fp_dark, encoding="utf-8")
        preview_files.extend([f"footprint_{written_mods[0].stem}.svg", f"footprint_{written_mods[0].stem}_dark.svg"])

    for sym_name, units in sym_lib.to_svg(style=1).items():
        safe = sym_name.replace(":", "_").replace("/", "_")
        for unit_idx, svg_text in units.items():
            suffix = "" if len(units) == 1 else f"_unit{unit_idx}"
            out_name = f"symbol_{safe}{suffix}.svg"
            (OUT_DIR / out_name).write_text(svg_text, encoding="utf-8")
            preview_files.append(out_name)

    manifest = {
        "project": PROJECT_FILE.name,
        "footprints_extracted": [p.name for p in written_mods],
        "symbols_extracted": [s.name for s in sym_lib.symbols],
        "tables": ["fp-lib-table", "sym-lib-table"],
        "previews": preview_files,
    }
    (OUT_DIR / "library_extraction_manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")

    print(
        f"Extracted {len(written_mods)} footprint(s) and {len(sym_lib.symbols)} symbol(s), "
        f"wrote fp-lib-table/sym-lib-table, and rendered {len(preview_files)} preview SVG(s)"
    )


if __name__ == "__main__":
    main()
