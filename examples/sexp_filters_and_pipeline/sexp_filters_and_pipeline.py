"""Lossless S-expression queries, pad-size normalization, and KiCadFilterPipeline."""

from __future__ import annotations

import json
import tempfile
from pathlib import Path

from kicad_monkey import (
    KiCadFilterPipeline,
    KiCadFootprint,
    extract_footprints_from_pcb,
    find_all_elements,
    format_kicad_sexp,
    normalize_unsafe_footprint_pad_sizes,
    parse_sexp,
)

HERE = Path(__file__).resolve().parent
INPUT_PCB = HERE.parent / "assets" / "projects" / "hlr_sot23" / "hlr_test.kicad_pcb"
OUT_DIR = HERE / "output"


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    # 1. Extract a standalone .kicad_mod footprint via a temporary directory (keeps output/ tidy)
    with tempfile.TemporaryDirectory(prefix="km_sexp_example_") as tmp:
        tmp_dir = Path(tmp)
        count = extract_footprints_from_pcb(INPUT_PCB, tmp_dir, overwrite=True)
        extracted_files = sorted(tmp_dir.glob("*.kicad_mod"))
        assert count > 0 and extracted_files, "Expected at least one footprint in hlr_test.kicad_pcb"
        raw_text = extracted_files[0].read_text(encoding="utf-8")

    raw_mod = OUT_DIR / "original_footprint.kicad_mod"
    raw_mod.write_text(raw_text, encoding="utf-8")
    first_fp = KiCadFootprint.from_file(raw_mod)

    # 2. Introduce an unsafe zero-dimension pad in an S-expression copy to demonstrate repair
    sexp_tree = parse_sexp(raw_text)
    pad_nodes = find_all_elements(sexp_tree, "pad")
    for pad_node in pad_nodes[:1]:
        for child in pad_node:
            if isinstance(child, list) and child and child[0] == "size":
                child[1] = 0.0  # Simulate a malformed 0-width pad from a third-party converter

    broken_mod = OUT_DIR / "unsafe_pad_footprint.kicad_mod"
    broken_mod.write_text(format_kicad_sexp(sexp_tree) + "\n", encoding="utf-8")

    # 3. Targeted AST repair: normalize_unsafe_footprint_pad_sizes() fixes only the bad pad
    #    while preserving every untouched graphic and token.
    norm = normalize_unsafe_footprint_pad_sizes(parse_sexp(broken_mod.read_text(encoding="utf-8")))
    repaired_mod = OUT_DIR / "repaired_pad_footprint.kicad_mod"
    repaired_mod.write_text(format_kicad_sexp(norm.expression) + "\n", encoding="utf-8")

    # 4. Full KiCadFilterPipeline cleanup (strips documentation/non-manufacturing layers & normalizes pads)
    filtered_mod = OUT_DIR / "filtered_footprint.kicad_mod"
    KiCadFilterPipeline().filter_footprint(broken_mod, filtered_mod)

    # 5. Compare before, targeted AST repair, and full filter pipeline outputs
    fp_before = KiCadFootprint.from_file(broken_mod)
    fp_repaired = KiCadFootprint.from_file(repaired_mod)
    fp_filtered = KiCadFootprint.from_file(filtered_mod)

    report = {
        "footprint_name": first_fp.name,
        "pad_count": len(pad_nodes),
        "normalization_changes": [
            {
                "pad_name": c.pad_name,
                "original_size": list(c.original_size),
                "replacement_size": list(c.replacement_size),
            }
            for c in norm.changes
        ],
        "pad_1_before_mm": [fp_before.pads[0].size_x, fp_before.pads[0].size_y],
        "pad_1_repaired_mm": [fp_repaired.pads[0].size_x, fp_repaired.pads[0].size_y],
        "pad_1_filtered_mm": [fp_filtered.pads[0].size_x, fp_filtered.pads[0].size_y],
        "lines_before": len(fp_before.fp_lines),
        "lines_repaired": len(fp_repaired.fp_lines),
        "lines_filtered": len(fp_filtered.fp_lines),
        "models_preserved": len(fp_filtered.models),
    }
    (OUT_DIR / "sexp_pipeline_report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(
        f"Processed {first_fp.name}: {len(norm.changes)} unsafe pad(s) normalized "
        f"({report['pad_1_before_mm']} -> {report['pad_1_repaired_mm']} mm), "
        f"lines: {report['lines_before']} (orig) / {report['lines_repaired']} (repaired) / "
        f"{report['lines_filtered']} (filtered)"
    )


if __name__ == "__main__":
    main()
