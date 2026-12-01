"""Agent-first Design Review bundle command (``kcr dr`` / ``kcr design``).

Produces a clean, human- and agent-navigable D0 review bundle aligned with
Altium Cruncher's ``acr dr`` layout:

- ``README.md`` — concise agent-first review guide + quick counts
- ``design_review_manifest.json`` — machine index (schema ``d0``)
- ``design_review_report.json`` — schematic page render outcomes & counts
- ``review_summary.json`` — compact LLM-first index (components, nets, power rails,
  ERC hints, directives, notes, sheets, boards)
- ``compilation.json`` — authoritative compiled schematic connectivity graph
- ``bom.csv`` — variant-resolved flat BOM
- ``notes.json`` — consolidated non-empty schematic notes & free text with SVG bboxes
- ``schematics/<Sheet>.svg`` + ``<Sheet>.layout.json`` — clean B&W schematic SVGs
  plus lightweight SVG-space bounding-box sidecars
- ``pcb/`` — ``pnp.csv``, ``board_summary.json``, ``routing_context.json``,
  ``manifest.json``, and ``layers/<LAYER>.svg`` (copper-layer review SVGs)
- ``source_documents/`` — opt-in raw design/netlist dumps via ``--include-source-docs``
"""

from __future__ import annotations

import argparse
import json
import logging
import re
import tempfile
import time
import xml.etree.ElementTree as ET
from collections.abc import Callable, Mapping
from dataclasses import dataclass, replace
from pathlib import Path
from typing import TYPE_CHECKING, Any, Protocol

from kicad_cruncher.kicad_cruncher_common import (
    find_kicad_project_in_cwd,
    supported_design_input_suffixes,
)
from kicad_cruncher.logging_utils import stage_done_text, stage_progress_text, stage_start_text

from ._design_review_console import DesignReviewUI
from ._design_review_layout import build_page_layout
from ._design_review_pcb import (
    build_board_summary,
    build_routing_context,
    encode_pnp_csv,
)
from ._design_review_summary import (
    build_consolidated_notes_payload,
    build_design_summary_section,
    collect_sheet_notes,
    encode_bom_csv,
    extract_design_components,
    extract_design_erc_hints,
    extract_design_nets,
    extract_power_rails,
    extract_sheet_directives,
)
from .kicad_cruncher_transaction import (
    publish_staged_tree as _publish_design_review_tree,
)

log = logging.getLogger(__name__)

DESIGN_REVIEW_MANIFEST_D0_SCHEMA = "kicad_cruncher.design_review_manifest.d0"
DESIGN_REVIEW_REPORT_SCHEMA = "kicad_cruncher.design_review_report.a0"
PCB_SVG_MANIFEST_SCHEMA = "kicad_cruncher.pcb_svg_manifest.a0"

# The design review's warning for a board with nothing to plot; the Rust
# Cruncher reports the same text. Such a board still gets its (empty) SVGs.
NOTHING_TO_PLOT_WARNING = "board has no outline on Edge.Cuts and nothing to plot"

if TYPE_CHECKING:
    from kicad_monkey import KiCadDesign, KiCadPcb

JsonObject = dict[str, Any]
Artifact = dict[str, Any]
ProgressCallback = Callable[[str], None]


class _SchematicInstanceLike(Protocol):
    """Typed subset of KiCad schematic instance fields used by this command."""

    sheet_name: str
    source_path: Path | None
    sheet_path: str
    sheet_number: int
    sheet_count: int
    instance_index: int
    sheet_path_uuids: str
    sheet_instance_path: str
    schematic: Any


class _PcbReviewRenderCacheLike(Protocol):
    """Typed subset of the PCB SVG render cache used by design review."""

    def root_svg(self, pcb: KiCadPcb, layers: list[str] | None) -> ET.Element: ...


_SVG_NS = "http://www.w3.org/2000/svg"
_XLINK_NS = "http://www.w3.org/1999/xlink"
_DRAWABLE_TAGS = {"circle", "ellipse", "line", "path", "polygon", "polyline", "rect"}
_PCB_EDGE_COLOR = "#000000"
_PCB_TRACE_COLOR = "#B8B8B8"
_PCB_PAD_COLOR = "#000000"
_PCB_PTH_DRILL_COLOR = "#2563EB"
_PCB_PTH_SLOT_COLOR = "#0891B2"
_PCB_NPTH_DRILL_COLOR = "#DC2626"
_PCB_NPTH_SLOT_COLOR = "#F97316"
_PCB_UNKNOWN_HOLE_COLOR = "#6B7280"
_SCHEMATIC_REVIEW_THEME = "kicad_cruncher.design_review.schematic_svg.a0"

ET.register_namespace("", _SVG_NS)
ET.register_namespace("xlink", _XLINK_NS)


@dataclass(frozen=True, slots=True)
class DesignReviewBundle:
    """Files and counts emitted for one D0 design-review bundle."""

    output_dir: Path
    review_summary_path: Path
    compilation_path: Path
    bom_path: Path
    notes_path: Path
    report_path: Path
    manifest_path: Path
    readme_path: Path
    manifest: JsonObject
    component_count: int
    net_count: int
    schematic_svgs: list[Artifact]
    pcb_svgs: list[Artifact]
    source_documents: list[dict[str, str]]


def _resolve_input_file(raw_file: str | None) -> Path | None:
    """Resolve an explicit file or auto-detect a project in CWD (or immediate child dir)."""
    if raw_file:
        input_file = Path(raw_file).resolve()
        if input_file.exists():
            return input_file
        log.error("File not found: %s", input_file)
        return None

    input_file = find_kicad_project_in_cwd()
    if input_file is not None:
        log.info("Auto-detected project: %s", input_file.name)
        return input_file.resolve()

    # Check immediate child directories (matching acr dr convenience).
    child_projects: list[Path] = []
    for child in sorted(Path.cwd().iterdir()):
        if child.is_dir() and not child.name.startswith("."):
            child_projects.extend(sorted(child.glob("*.kicad_pro")))
    if len(child_projects) == 1:
        log.info("Auto-detected project: %s", child_projects[0].relative_to(Path.cwd()))
        return child_projects[0].resolve()

    log.error("No file specified and no single .kicad_pro found in current directory")
    log.info("Usage: kicad-cruncher dr [project.kicad_pro | schematic.kicad_sch]")
    return None


def _validate_input_suffix(input_file: Path) -> bool:
    """Return whether the input file suffix is supported for design review."""
    suffix = input_file.suffix.lower()
    if suffix in supported_design_input_suffixes():
        return True
    log.error("Unsupported file type: %s", suffix)
    log.info("Supported types: .kicad_pro, .kicad_sch")
    return False


def _resolve_design_output_dir(output: Path | None) -> Path:
    """Resolve the design destination without creating it before staging succeeds."""
    return output if output is not None else Path("output") / "design_review"


def _safe_filename(value: str, *, fallback: str = "artifact") -> str:
    """Return a filesystem-safe filename stem."""
    text = re.sub(r"[^A-Za-z0-9_.-]+", "_", value.strip())
    text = re.sub(r"_+", "_", text).strip("_.-")
    return text or fallback


def _relpath(path: Path, root: Path) -> str:
    return str(path.relative_to(root)).replace("\\", "/")


def _manifest_artifact_paths(manifest: JsonObject) -> list[str]:
    """Return every bundle-relative artifact path from the D0 review manifest."""
    paths: list[str] = []
    files = manifest.get("files")
    if not isinstance(files, dict):
        raise ValueError("Design-review manifest files must be an object")
    for key in ("readme", "review_summary", "compilation", "report"):
        value = files.get(key)
        if not isinstance(value, str):
            raise ValueError(f"Design-review manifest files.{key} must be a string")
        paths.append(value)

    designs = manifest.get("designs")
    if not isinstance(designs, list) or not designs:
        raise ValueError("Design-review manifest designs must be a non-empty list")
    for design_entry in designs:
        if not isinstance(design_entry, dict):
            raise ValueError("Design-review manifest design entry must be an object")
        d_files = design_entry.get("files")
        if not isinstance(d_files, dict):
            raise ValueError("Design-review manifest design.files must be an object")
        for key in ("bom", "notes"):
            value = d_files.get(key)
            if not isinstance(value, str):
                raise ValueError(f"Design-review manifest design.files.{key} must be a string")
            paths.append(value)

        sheets = design_entry.get("sheets")
        if not isinstance(sheets, list):
            raise ValueError("Design-review manifest design.sheets must be a list")
        for sheet in sheets:
            if not isinstance(sheet, dict):
                raise ValueError("Design-review manifest sheet entry must be an object")
            if sheet.get("status") == "written":
                for key in ("svg", "layout"):
                    val = sheet.get(key)
                    if not isinstance(val, str):
                        raise ValueError(f"Design-review manifest sheet.{key} must be a string")
                    paths.append(val)

        boards = design_entry.get("boards")
        if not isinstance(boards, list):
            raise ValueError("Design-review manifest design.boards must be a list")
        for board in boards:
            if not isinstance(board, dict):
                raise ValueError("Design-review manifest board entry must be an object")
            if board.get("status") == "written":
                for key in ("pnp", "board_summary", "routing_context", "svg_manifest"):
                    val = board.get(key)
                    if not isinstance(val, str):
                        raise ValueError(f"Design-review manifest board.{key} must be a string")
                    paths.append(val)
                layers = board.get("layers", [])
                if not isinstance(layers, list):
                    raise ValueError("Design-review manifest board.layers must be a list")
                for layer in layers:
                    if not isinstance(layer, dict) or not isinstance(layer.get("file"), str):
                        raise ValueError("Design-review manifest layer.file must be a string")
                    paths.append(layer["file"])

        src_docs = design_entry.get("source_documents")
        if src_docs is not None:
            if not isinstance(src_docs, list):
                raise ValueError("Design-review manifest source_documents must be a list")
            for doc in src_docs:
                if not isinstance(doc, dict) or not isinstance(doc.get("file"), str):
                    raise ValueError("Design-review manifest source_documents[].file must be a string")
                paths.append(doc["file"])
    return paths


def _validate_design_review_manifest_artifacts(manifest: JsonObject, output_dir: Path) -> None:
    """Require safe, contained, existing files before publishing a manifest."""
    root = output_dir.resolve()
    for value in _manifest_artifact_paths(manifest):
        segments = value.split("/")
        if (
            not value
            or value.startswith("/")
            or re.match(r"^[A-Za-z]:", value)
            or "\\" in value
            or any(segment in {"", ".", ".."} for segment in segments)
        ):
            raise ValueError(
                f"Design-review manifest artifact path is not safe bundle-relative: {value!r}"
            )
        candidate = root.joinpath(*segments).resolve()
        try:
            candidate.relative_to(root)
        except ValueError as error:
            raise ValueError(
                f"Design-review manifest artifact escapes the bundle: {value!r}"
            ) from error
        if not candidate.is_file():
            raise ValueError(
                f"Design-review manifest artifact does not exist before publication: {value!r}"
            )


def _write_json(path: Path, payload: Mapping[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(payload, indent=2, ensure_ascii=False, allow_nan=False) + "\n",
        encoding="utf-8",
    )


def _emit_progress(progress: ProgressCallback | None, message: str) -> None:
    if progress is not None:
        progress(message)


def _sheet_svg_stems(instances: list[_SchematicInstanceLike]) -> list[str]:
    """Assign clean sheet filename stems matching ``acr dr`` conventions.

    Uses the real ``.kicad_sch`` stem (or sheet name). When a sheet file is
    instantiated multiple times across hierarchy channels, appends
    ``__<ChannelName>`` (and numeric suffix if still colliding).
    """
    raw_stems = []
    for inst in instances:
        if inst.source_path is not None:
            stem = Path(str(inst.source_path)).stem
        elif inst.sheet_name:
            stem = str(inst.sheet_name)
        else:
            stem = f"sheet_{int(inst.sheet_number):02d}"
        raw_stems.append(_safe_filename(stem, fallback="sheet"))

    counts: dict[str, int] = {}
    for stem in raw_stems:
        counts[stem.casefold()] = counts.get(stem.casefold(), 0) + 1

    used: set[str] = set()
    result: list[str] = []
    for inst, stem in zip(instances, raw_stems, strict=True):
        candidate = stem
        if counts[stem.casefold()] > 1:
            channel = _safe_filename(
                str(inst.sheet_name or inst.sheet_path.strip("/") or f"ch{inst.instance_index}"),
                fallback=f"ch{inst.instance_index}",
            )
            if channel.casefold() != stem.casefold():
                candidate = f"{stem}__{channel}"
        base = candidate
        suffix = 2
        while candidate.casefold() in used:
            candidate = f"{base}_{suffix}"
            suffix += 1
        used.add(candidate.casefold())
        result.append(candidate)
    return result


def _render_schematic_svgs(
    design: KiCadDesign,
    output_dir: Path,
    *,
    notes_by_sheet: Mapping[str, list[dict[str, Any]]],
    progress: ProgressCallback | None = None,
    ui: DesignReviewUI | None = None,
) -> tuple[list[Artifact], list[dict[str, Any]], dict[str, dict[str, Any]]]:
    """Write clean B&W schematic SVGs + SVG-space ``.layout.json`` sidecars.

    Returns ``(sheets_meta, report_pages, note_enrichment)``.
    """
    from kicad_monkey import (
        SCHEMATIC_SVG_BLACK_AND_WHITE_ROLE_COLORS,
        KiCadSvgRenderOptions,
        render_ir_to_svg,
    )

    schematic_dir = output_dir / "schematics"
    options = KiCadSvgRenderOptions.enriched_default().with_schematic_role_colors(
        SCHEMATIC_SVG_BLACK_AND_WHITE_ROLE_COLORS
    )
    profile_obj = options.profile
    profile_value = str(getattr(profile_obj, "value", profile_obj))

    instances = list(design.schematic_instances())
    stems = _sheet_svg_stems(instances)
    sheets_meta: list[Artifact] = []
    report_pages: list[dict[str, Any]] = []
    note_enrichment: dict[str, dict[str, Any]] = {}

    if ui is not None and instances:
        ui.section("Schematics", f"({len(instances)})")
    name_width = min(
        max(
            (
                len(
                    Path(str(inst.source_path)).name
                    if inst.source_path is not None
                    else f"{stem}.kicad_sch"
                )
                for inst, stem in zip(instances, stems, strict=True)
            ),
            default=14,
        ),
        34,
    )
    _emit_progress(progress, f"rendering {len(instances)} schematic SVG(s)")
    for index, (instance, stem) in enumerate(zip(instances, stems, strict=True), start=1):
        source_path = instance.source_path
        sheet_filename = (
            Path(str(source_path)).name
            if source_path is not None
            else f"{stem}.kicad_sch"
        )
        sheet_label = str(instance.sheet_path or "/")
        page_ref = str(instance.sheet_instance_path or instance.sheet_path_uuids or f"page-{index}")
        _emit_progress(
            progress,
            f"rendering schematic SVG {index}/{len(instances)}: {sheet_label}",
        )
        svg_rel = f"schematics/{stem}.svg"
        layout_rel = f"schematics/{stem}.layout.json"
        svg_path = output_dir / svg_rel
        layout_path = output_dir / layout_rel
        t_sheet = time.perf_counter()

        try:
            if ui is not None:
                with ui.spinner(
                    f"Rendering schematic {sheet_filename}...",
                    log_when_plain=False,
                ):
                    ir = design.to_schematic_instance_ir(instance)
                    root_attrs = {
                        "data-review-theme": _SCHEMATIC_REVIEW_THEME,
                        "data-enrichment-schema": "kicad_cruncher.schematic.svg.enrichment.d0",
                        "data-page-ref": page_ref,
                        "data-source": sheet_filename,
                        "data-sheet-path": sheet_label,
                        "data-profile": profile_value,
                    }
                    svg_text = render_ir_to_svg(
                        ir,
                        options=options,
                        root_extra_attrs=root_attrs,
                    )
                    layout_payload, page_note_extra = build_page_layout(
                        sheet_name=sheet_filename,
                        sheet_path=sheet_label,
                        page_ref=page_ref,
                        svg_relpath=svg_rel,
                        svg_text=svg_text,
                        sheet_notes=notes_by_sheet.get(sheet_filename, ()),
                    )
            else:
                ir = design.to_schematic_instance_ir(instance)
                root_attrs = {
                    "data-review-theme": _SCHEMATIC_REVIEW_THEME,
                    "data-enrichment-schema": "kicad_cruncher.schematic.svg.enrichment.d0",
                    "data-page-ref": page_ref,
                    "data-source": sheet_filename,
                    "data-sheet-path": sheet_label,
                    "data-profile": profile_value,
                }
                svg_text = render_ir_to_svg(
                    ir,
                    options=options,
                    root_extra_attrs=root_attrs,
                )
                layout_payload, page_note_extra = build_page_layout(
                    sheet_name=sheet_filename,
                    sheet_path=sheet_label,
                    page_ref=page_ref,
                    svg_relpath=svg_rel,
                    svg_text=svg_text,
                    sheet_notes=notes_by_sheet.get(sheet_filename, ()),
                )
            note_enrichment.update(page_note_extra)

            # Embed only a tiny pointer metadata tag (no multi-MB graph blob).
            metadata = {
                "schema": "kicad_cruncher.schematic.svg.enrichment.d0",
                "compilation_artifact": "../compilation.json",
                "layout_artifact": f"{stem}.layout.json",
                "sheet": sheet_filename,
                "sheet_path": sheet_label,
                "page_ref": page_ref,
            }
            metadata_elem = ET.Element(
                "metadata",
                {"id": "schematic-enrichment-d0", "data-schema": metadata["schema"]},
            )
            metadata_elem.text = json.dumps(metadata, ensure_ascii=False)
            closing = svg_text.rfind("</svg>")
            if closing < 0:
                raise ValueError("Schematic renderer omitted SVG closing element")
            svg_text = (
                svg_text[:closing]
                + ET.tostring(metadata_elem, encoding="unicode")
                + "\n"
                + svg_text[closing:]
            )
            svg_path.parent.mkdir(parents=True, exist_ok=True)
            svg_path.write_text(svg_text, encoding="utf-8")
            _write_json(layout_path, layout_payload)
        except Exception as exc:  # noqa: BLE001
            reason = str(exc) or type(exc).__name__
            log.warning("Schematic SVG unavailable (%s): %s", sheet_filename, reason)
            if ui is not None:
                ui.step_warn(f"{sheet_filename}:", reason)
            sheets_meta.append(
                {
                    "sheet": sheet_filename,
                    "sheet_name": str(instance.sheet_name or stem),
                    "sheet_path": sheet_label,
                    "sheet_number": int(instance.sheet_number),
                    "sheet_count": int(instance.sheet_count),
                    "page_ref": page_ref,
                    "status": "unavailable",
                    "reason": reason,
                }
            )
            report_pages.append(
                {
                    "sheet": sheet_filename,
                    "sheet_path": sheet_label,
                    "page_ref": page_ref,
                    "status": "unavailable",
                    "reason": reason,
                    "errors": 1,
                    "warnings": 0,
                    "infos": 0,
                }
            )
            continue

        _emit_progress(
            progress,
            f"wrote schematic SVG {index}/{len(instances)}: {svg_rel}",
        )
        if ui is not None:
            ui.step_ok(
                sheet_filename.ljust(name_width),
                target=svg_rel,
                elapsed_s=time.perf_counter() - t_sheet,
            )
        sheets_meta.append(
            {
                "sheet": sheet_filename,
                "sheet_name": str(instance.sheet_name or stem),
                "sheet_path": sheet_label,
                "sheet_number": int(instance.sheet_number),
                "sheet_count": int(instance.sheet_count),
                "page_ref": page_ref,
                "status": "written",
                "svg": svg_rel,
                "layout": layout_rel,
            }
        )
        report_pages.append(
            {
                "sheet": sheet_filename,
                "sheet_path": sheet_label,
                "page_ref": page_ref,
                "file": svg_rel,
                "layout": layout_rel,
                "status": "written",
                "errors": 0,
                "warnings": 0,
                "infos": 0,
            }
        )
    return sheets_meta, report_pages, note_enrichment


def _pcb_layer_name(layer: object) -> str:
    return str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "")


def _pcb_copper_layers(pcb: KiCadPcb) -> list[str]:
    return [
        name
        for layer in getattr(pcb, "layers", []) or []
        if (name := _pcb_layer_name(layer)).endswith(".Cu")
    ]


def _svg_local_name(tag: str) -> str:
    return tag.rsplit("}", 1)[-1] if "}" in tag else tag


def _style_with_color(style: str, color: str) -> str:
    parts: list[str] = []
    seen: set[str] = set()
    for raw_part in style.split(";"):
        part = raw_part.strip()
        if not part or ":" not in part:
            continue
        key, value = [item.strip() for item in part.split(":", 1)]
        if key in {"fill", "stroke"} and value.lower() != "none":
            value = color
        seen.add(key)
        parts.append(f"{key}:{value}")
    if "stroke-linecap" not in seen:
        parts.append("stroke-linecap:round")
    if "stroke-linejoin" not in seen:
        parts.append("stroke-linejoin:round")
    return "; ".join(parts)


def _set_svg_element_color(element: ET.Element, color: str) -> None:
    local_name = _svg_local_name(element.tag)
    style = element.get("style")
    if style:
        element.set("style", _style_with_color(style, color))
    if local_name in _DRAWABLE_TAGS:
        fill = element.get("fill")
        if fill is not None and fill.lower() != "none":
            element.set("fill", color)
        stroke = element.get("stroke")
        if stroke is not None and stroke.lower() != "none":
            element.set("stroke", color)


def _is_drill_review_category(attrs: dict[str, str]) -> bool:
    return (
        attrs.get("data-ref", "") in {"drill_overlay", "pad_hole"}
        or attrs.get("data-primitive", "") in {"pad-hole", "via-hole"}
        or attrs.get("data-hole-render", "") in {"drill", "slot"}
    )


def _is_edge_review_category(attrs: dict[str, str]) -> bool:
    return (
        attrs.get("data-layer-name", "") == "Edge.Cuts"
        or attrs.get("data-layer-role", "") == "board-outline"
        or "Edge.Cuts" in attrs.get("data-layer-names", "")
    )


def _is_zone_review_category(attrs: dict[str, str]) -> bool:
    return attrs.get("data-ref", "") == "zone_fill" or attrs.get("data-primitive", "") == "zone"


def _is_track_review_category(attrs: dict[str, str]) -> bool:
    return attrs.get("data-ref", "") in {"segment", "track_arc", "via"} or attrs.get(
        "data-primitive", ""
    ) in {"track", "via"}


def _is_pad_review_category(attrs: dict[str, str]) -> bool:
    return (
        attrs.get("data-ref", "") in {"pad", "footprint"}
        or attrs.get("data-primitive", "") == "pad"
    )


def _is_copper_graphic_review_category(attrs: dict[str, str]) -> bool:
    return attrs.get("data-layer-role", "") == "copper"


def _svg_review_category(attrs: dict[str, str]) -> str:
    for category, predicate in (
        ("drill", _is_drill_review_category),
        ("edge", _is_edge_review_category),
        ("zone", _is_zone_review_category),
        ("track", _is_track_review_category),
        ("pad", _is_pad_review_category),
        ("copper_graphic", _is_copper_graphic_review_category),
    ):
        if predicate(attrs):
            return category
    return "other"


def _merged_data_attrs(chain: list[dict[str, str]], element: ET.Element) -> dict[str, str]:
    attrs: dict[str, str] = {}
    for item in chain:
        attrs.update(item)
    attrs.update({key: value for key, value in element.attrib.items() if key.startswith("data-")})
    return attrs


def _pcb_hole_review_color(attrs: dict[str, str]) -> str:
    plating = attrs.get("data-hole-plating", "")
    hole_kind = attrs.get("data-hole-kind", "")
    if plating not in {"plated", "non_plated"}:
        return _PCB_UNKNOWN_HOLE_COLOR
    is_non_plated = plating == "non_plated"
    if hole_kind == "slot":
        return _PCB_NPTH_SLOT_COLOR if is_non_plated else _PCB_PTH_SLOT_COLOR
    return _PCB_NPTH_DRILL_COLOR if is_non_plated else _PCB_PTH_DRILL_COLOR


def _apply_pcb_review_theme(element: ET.Element, chain: list[dict[str, str]] | None = None) -> None:
    """Apply review colours based on enriched SVG data attributes."""
    inherited = [] if chain is None else chain
    attrs = _merged_data_attrs(inherited, element)
    category = _svg_review_category(attrs)
    if category == "drill":
        _set_svg_element_color(element, _pcb_hole_review_color(attrs))
    elif category == "edge":
        _set_svg_element_color(element, _PCB_EDGE_COLOR)
    elif category in {"track", "zone", "copper_graphic"}:
        _set_svg_element_color(element, _PCB_TRACE_COLOR)
    elif category == "pad":
        _set_svg_element_color(element, _PCB_PAD_COLOR)

    next_chain = inherited
    own_data = {key: value for key, value in element.attrib.items() if key.startswith("data-")}
    if own_data:
        next_chain = [*inherited, own_data]
    for child in list(element):
        _apply_pcb_review_theme(child, next_chain)


def _top_level_svg_group_category(element: ET.Element) -> str:
    attrs = {key: value for key, value in element.attrib.items() if key.startswith("data-")}
    return _svg_review_category(attrs)


def _reorder_pcb_review_groups(root: ET.Element) -> None:
    """Sort top-level drawing groups into the requested review draw order."""
    order = {
        "track": 10,
        "zone": 20,
        "copper_graphic": 20,
        "edge": 30,
        "pad": 40,
        "drill": 50,
        "other": 25,
    }
    children = list(root)
    indexed = list(enumerate(children))

    def sort_key(item: tuple[int, ET.Element]) -> tuple[int, int]:
        index, child = item
        if _svg_local_name(child.tag) != "g":
            return (0, index)
        return (order.get(_top_level_svg_group_category(child), order["other"]), index)

    root[:] = [child for _index, child in sorted(indexed, key=sort_key)]


def _count_pcb_hole_records(root: ET.Element) -> int:
    """Count KiCad Monkey enriched drill/slot records in a styled SVG."""
    return sum(
        1
        for element in root.iter()
        if element.attrib.get("data-primitive") in {"pad-hole", "via-hole"}
        and element.attrib.get("data-hole-kind")
        and element.attrib.get("data-hole-plating")
    )


def _style_pcb_review_svg(svg_text: str, layer: str) -> tuple[str, int]:
    """Apply the design-review PCB visual contract to a rendered SVG string."""
    root = ET.fromstring(svg_text)
    root.set("data-review-theme", "kicad_cruncher.design_review.pcb_svg.a0")
    root.set("data-review-layer", layer)
    root.set("data-review-draw-order", "tracks,polygons-zones,edge-cuts,pads,drills-slots")
    _apply_pcb_review_theme(root)
    _reorder_pcb_review_groups(root)
    drill_slot_record_count = _count_pcb_hole_records(root)
    ET.indent(root, space="  ")
    return '<?xml version="1.0" encoding="UTF-8"?>\n' + ET.tostring(
        root,
        encoding="unicode",
        short_empty_elements=True,
    ), drill_slot_record_count


def _cached_pcb_review_svg_text(
    pcb: KiCadPcb,
    render_cache: _PcbReviewRenderCacheLike,
    layer: str,
) -> str:
    """Render one PCB review layer from a command-scoped cached board IR."""
    root_svg = render_cache.root_svg(pcb, [layer, "Edge.Cuts"])
    return ET.tostring(root_svg, encoding="unicode", short_empty_elements=True)


def _resolve_pcb_for_review(
    design: KiCadDesign,
    pcbdoc: str | None,
) -> tuple[KiCadPcb | None, Path | None, str | None]:
    """Resolve the PCB to include in the review bundle."""
    from kicad_monkey import KiCadPcb

    if pcbdoc:
        candidate = Path(pcbdoc)
        if not candidate.is_file() and design.project_path is not None:
            candidate = design.project_path.parent / pcbdoc
        if not candidate.is_file():
            return None, None, f"Requested board not found: {pcbdoc}"
        return KiCadPcb.from_file(candidate), candidate.resolve(), None

    pcb = design.pcb
    if pcb is None:
        return None, None, None
    pcb_path = (
        Path(str(design.pcb_path))
        if getattr(design, "pcb_path", None) is not None
        else Path("board.kicad_pcb")
    )
    return pcb, pcb_path, None


def _publish_pcb_section(
    design: KiCadDesign,
    output_dir: Path,
    *,
    pcbdoc: str | None,
    schematic_components: list[dict[str, Any]],
    schematic_nets: dict[str, dict[str, Any]],
    issues: list[str],
    progress: ProgressCallback | None = None,
    ui: DesignReviewUI | None = None,
) -> tuple[list[dict[str, Any]], list[Artifact]]:
    """Generate ``pcb/pnp.csv``, ``board_summary.json``, ``routing_context.json``, and layer SVGs."""
    pcb, pcb_path, err = _resolve_pcb_for_review(design, pcbdoc)
    if err is not None:
        issues.append(err)
        if ui is not None:
            ui.step_warn("Board unavailable:", err)
        return [
            {
                "board": Path(pcbdoc or "board").stem,
                "source_file": Path(pcbdoc or "board").name,
                "status": "unavailable",
                "reason": err,
            }
        ], []
    if pcb is None or pcb_path is None:
        _emit_progress(progress, "skipping PCB review artifacts: no board is attached")
        return [], []

    pcb_dir = output_dir / "pcb"
    layers_dir = pcb_dir / "layers"
    pcb_dir.mkdir(parents=True, exist_ok=True)
    layers_dir.mkdir(parents=True, exist_ok=True)

    pnp_rel = "pcb/pnp.csv"
    summary_rel = "pcb/board_summary.json"
    routing_rel = "pcb/routing_context.json"
    svg_manifest_rel = "pcb/manifest.json"

    if ui is not None:
        ui.section("Boards", pcb_path.name)
    t_meta = time.perf_counter()
    _emit_progress(progress, "writing PCB PnP, board summary, and routing context")
    (output_dir / pnp_rel).write_bytes(
        encode_pnp_csv(pcb, schematic_components=schematic_components)
    )
    summary_payload = build_board_summary(
        pcb=pcb,
        document_path=pcb_path,
        schematic_components=schematic_components,
        schematic_nets=schematic_nets,
    )
    _write_json(output_dir / summary_rel, summary_payload)
    routing_payload = build_routing_context(
        design=design,
        pcb=pcb,
        document_path=pcb_path,
    )
    _write_json(output_dir / routing_rel, routing_payload)
    if ui is not None:
        ui.step_ok(
            "PCB metadata",
            "pnp.csv, board_summary.json, routing_context.json",
            elapsed_s=time.perf_counter() - t_meta,
        )

    from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import (
        PcbSvgCompositionRenderCache,
        board_source_document_id,
    )

    copper_layers = _pcb_copper_layers(pcb)
    render_cache = PcbSvgCompositionRenderCache(
        pcb, document_id=board_source_document_id(pcb), page=True
    )
    if not render_cache.has_plot_geometry():
        log.warning("%s", f"Design review: {NOTHING_TO_PLOT_WARNING}")
        issues.append(NOTHING_TO_PLOT_WARNING)

    layer_artifacts: list[Artifact] = []
    layer_width = max((len(layer) for layer in copper_layers), default=8)
    _emit_progress(progress, f"rendering {len(copper_layers)} PCB copper-layer review SVG(s)")
    for index, copper_layer in enumerate(copper_layers, start=1):
        _emit_progress(
            progress,
            f"rendering PCB review SVG {index}/{len(copper_layers)}: {copper_layer}",
        )
        t_layer = time.perf_counter()
        if ui is not None:
            with ui.spinner(f"Rendering PCB layer {copper_layer}...", log_when_plain=False):
                svg_text = _cached_pcb_review_svg_text(pcb, render_cache, copper_layer)
                styled_svg, drill_slot_record_count = _style_pcb_review_svg(svg_text, copper_layer)
        else:
            svg_text = _cached_pcb_review_svg_text(pcb, render_cache, copper_layer)
            styled_svg, drill_slot_record_count = _style_pcb_review_svg(svg_text, copper_layer)
        layer_file = layers_dir / f"{_safe_filename(copper_layer)}.svg"
        layer_file.write_text(styled_svg, encoding="utf-8")
        rel_file = _relpath(layer_file, output_dir)
        _emit_progress(
            progress,
            f"wrote PCB review SVG {index}/{len(copper_layers)}: {rel_file}",
        )
        if ui is not None:
            ui.step_ok(
                copper_layer.ljust(layer_width),
                target=rel_file,
                elapsed_s=time.perf_counter() - t_layer,
            )
        layer_artifacts.append(
            {
                "layer": copper_layer,
                "file": rel_file,
                "included_layers": [copper_layer, "Edge.Cuts"],
                "drill_slot_record_count": drill_slot_record_count,
            }
        )

    _write_json(
        output_dir / svg_manifest_rel,
        {
            "schema": PCB_SVG_MANIFEST_SCHEMA,
            "board": pcb_path.stem,
            "source_file": pcb_path.name,
            "layers": layer_artifacts,
            "views": [],
        },
    )

    board_entry: dict[str, Any] = {
        "board": pcb_path.stem,
        "source_file": pcb_path.name,
        "status": "written",
        "pnp": pnp_rel,
        "board_summary": summary_rel,
        "routing_context": routing_rel,
        "svg_manifest": svg_manifest_rel,
        "layers": layer_artifacts,
        "views": [],
    }
    return [board_entry], layer_artifacts


def _render_readme(
    *,
    input_file: Path,
    summary: Mapping[str, Any],
    manifest: Mapping[str, Any],
) -> str:
    """Render a concise, agent-first README.md aligned with ``acr dr`` D0."""
    counts = summary.get("counts", {})
    if not isinstance(counts, Mapping):
        counts = {}
    issues = manifest.get("issues", [])
    lines: list[str] = [
        "# KiCad Design Review Bundle",
        "",
        f"Input: `{input_file.name}` (`design`)",
        "",
        "## Start Here (Recommended Agent Workflow)",
        "",
        "1. **`review_summary.json`** — Start here first. Compact LLM-friendly index of sheets, "
        "components (designator, value, MPN, manufacturer, footprint, fitted/DNP), human-readable "
        "nets (`Ref.Pin(PinName)`), power rails (with decoupling cap counts), ERC hints "
        "(single-pin nets, unconnected pins, multi-output/undriven-input checks), design directives "
        "(differential pairs, netclass flags, rule areas, NoERC), consolidated notes, and PCB pointers.",
        "2. **`bom.csv`** (and **`pcb/pnp.csv`**) — Quick-scan variant-resolved flat BOM and "
        "component placement table (board-origin mm, side, rotation, mount type, fitted/DNP).",
        "3. **`notes.json`** — All non-empty schematic text boxes and free text grouped by "
        "`.kicad_sch`, including SVG bounding boxes and nearest components.",
        "4. **`schematics/<Sheet>.svg` + `<Sheet>.layout.json`** — Clean black-and-white schematic "
        "SVGs named after KiCad schematic files (repeated channels append `__<Channel>`). Each "
        "`.layout.json` maps component designators, notes, and nets to exact SVG `viewBox` "
        "bounding boxes (`[x, y, w, h]`, Y-down mm) so you can crop or highlight any sub-circuit "
        "directly from the SVG.",
        "5. **`pcb/board_summary.json` & `pcb/routing_context.json`** — Physical layer stackup "
        "(thickness, dielectric Dk/Df, finish), board dimensions/area/cutouts, drill/via table, "
        "copper zone map, schematic-to-PCB reconciliation, and authored net classes / design rules.",
        "6. **`pcb/layers/<LAYER>.svg`** — High-contrast copper-layer review plots (black pads "
        "and board outline, light-gray copper/zones, color-coded PTH/NPTH drills and slots) with "
        "`data-component`, `data-net`, `data-hole-plating`, and `data-hole-kind` attributes.",
        "7. **`compilation.json`** — Authoritative compiled schematic connectivity graph "
        "(`kicad_monkey.compiled_schematic_graph.a0`) for exact occurrence-scoped cross-sheet identity.",
        "",
        "## Need Deeper Inspection? Other `kcr` Tools",
        "",
        "This bundle omits multi-megabyte raw dumps by default to stay fast and focused. "
        "If your review needs additional raw data or custom renders, invoke `kcr` directly:",
        "",
        "- `kcr dr --include-source-docs` — also write raw `<stem>_design.json`, "
        "`<stem>_netlist.json`, and `<stem>_netlist.net` under `source_documents/`",
        "- `kcr pcb-svg <project.kicad_pro|board.kicad_pcb>` — custom PCB layer/view composites",
        "- `kcr toon <project.kicad_pro|board.kicad_pcb>` — 3D STEP HLR assembly illustrations",
        "- `kcr bom` / `kcr pnp` / `kcr jlc` — grouped, JLC, or XLSX BOM/PnP exports",
        "- `kcr fab` / `kcr gerbz` / `kcr ipc2581` — fabrication Gerber, drill, and IPC-2581 outputs",
        "- Run `kcr --help` for the full command list.",
        "",
        "## Bundle Notes",
        "",
        "- Authored PCB rules in `pcb/routing_context.json` reflect design intent; Cruncher does "
        "not run batch DRC during export.",
        "- Only files referenced by `design_review_manifest.json` are active outputs of this run.",
        "",
        "## Quick Counts",
        "",
        f"- Schematic sheets: {counts.get('sheets', 0)}",
        f"- Components: {counts.get('components', 0)} "
        f"({counts.get('fitted_components', 0)} fitted, {counts.get('dnp_components', 0)} DNP)",
        f"- Nets: {counts.get('nets', 0)}",
        f"- Boards: {counts.get('boards', 0)}",
        f"- Notes / free text: {counts.get('notes', 0)} / {counts.get('free_text', 0)}",
        "",
    ]

    if isinstance(issues, list) and issues:
        lines.extend(["## Notices", ""])
        for item in issues:
            lines.append(f"- {item}")
        lines.append("")

    return "\n".join(lines)


def write_design_review_bundle(
    input_file: Path,
    output_dir: Path,
    *,
    variant: str | None = None,
    pcbdoc: str | None = None,
    include_source_docs: bool = False,
    include_indexes: bool = True,
    progress: ProgressCallback | None = None,
    ui: DesignReviewUI | None = None,
) -> DesignReviewBundle:
    """Transactionally publish the D0 design-review bundle."""
    output_parent = output_dir.resolve().parent
    output_parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(
        prefix=".kicad-cruncher-design-",
        dir=output_parent,
    ) as temporary:
        staging = Path(temporary) / "output"
        bundle = _write_design_review_bundle_staged(
            input_file,
            staging,
            variant=variant,
            pcbdoc=pcbdoc,
            include_source_docs=include_source_docs,
            include_indexes=include_indexes,
            progress=progress,
            ui=ui,
        )
        _publish_design_review_tree(staging, output_dir)

        def published(path: Path) -> Path:
            return output_dir / path.relative_to(staging)

        return replace(
            bundle,
            output_dir=output_dir,
            review_summary_path=published(bundle.review_summary_path),
            compilation_path=published(bundle.compilation_path),
            bom_path=published(bundle.bom_path),
            notes_path=published(bundle.notes_path),
            report_path=published(bundle.report_path),
            manifest_path=published(bundle.manifest_path),
            readme_path=published(bundle.readme_path),
        )


def _write_design_review_bundle_staged(
    input_file: Path,
    output_dir: Path,
    *,
    variant: str | None = None,
    pcbdoc: str | None = None,
    include_source_docs: bool = False,
    include_indexes: bool = True,
    progress: ProgressCallback | None = None,
    ui: DesignReviewUI | None = None,
) -> DesignReviewBundle:
    """Write a complete D0 bundle into an unpublished staging directory."""
    from kicad_monkey import KiCadDesign
    from kicad_monkey.kicad_compiled_schematic_graph import build_compiled_schematic_graph

    output_dir.mkdir(parents=True, exist_ok=True)
    if ui is not None:
        ui.section("Preparation")
    t_load = time.perf_counter()
    _emit_progress(progress, f"loading design from {input_file}")
    if ui is not None:
        with ui.spinner(f"Loading {input_file.name}..."):
            design = KiCadDesign.from_file(input_file)
    else:
        design = KiCadDesign.from_file(input_file)
    if ui is not None:
        ui.step_ok("Loaded design", input_file.name, elapsed_s=time.perf_counter() - t_load)

    issues: list[str] = []

    t_compile = time.perf_counter()
    _emit_progress(progress, "compiling schematic connectivity graph")
    if ui is not None:
        with ui.spinner("Compiling schematic connectivity graph..."):
            netlist = design.to_netlist()
            compilation_payload = build_compiled_schematic_graph(design).to_json()
    else:
        netlist = design.to_netlist()
        compilation_payload = build_compiled_schematic_graph(design).to_json()
    compilation_path = output_dir / "compilation.json"
    _write_json(compilation_path, compilation_payload)

    # 1. Extract variant-resolved components, human-readable nets, notes, ERC hints, rails, directives.
    effective_variant, available_variants, components = extract_design_components(
        design, netlist, variant=variant
    )
    nets = extract_design_nets(netlist, components)
    if ui is not None:
        ui.step_ok(
            "Compiled schematics",
            f"{len(components)} component(s), {len(nets)} net(s)",
            elapsed_s=time.perf_counter() - t_compile,
        )

    notes_by_sheet: dict[str, list[dict[str, Any]]] = {}
    for inst in design.schematic_instances():
        sheet_filename = (
            Path(str(inst.source_path)).name
            if inst.source_path is not None
            else f"{inst.sheet_name or 'root'}.kicad_sch"
        )
        if sheet_filename not in notes_by_sheet:
            notes_by_sheet[sheet_filename] = collect_sheet_notes(sheet_filename, inst.schematic)

    # 2. Render schematic SVGs + SVG-space .layout.json sidecars.
    sheets_meta, report_pages, note_enrichment = _render_schematic_svgs(
        design,
        output_dir,
        notes_by_sheet=notes_by_sheet,
        progress=progress,
        ui=ui,
    )

    # 3. Consolidated notes.json & flat bom.csv.
    _emit_progress(progress, "writing BOM and consolidated notes")
    notes_payload = build_consolidated_notes_payload(
        source_input=input_file.name,
        notes_by_sheet=notes_by_sheet,
        note_enrichment=note_enrichment,
    )
    notes_path = output_dir / "notes.json"
    _write_json(notes_path, notes_payload)

    bom_path = output_dir / "bom.csv"
    bom_path.write_bytes(encode_bom_csv(components))

    # 4. PCB artifacts (pnp.csv, board_summary.json, routing_context.json, layers/*.svg).
    boards_meta, pcb_svgs = _publish_pcb_section(
        design,
        output_dir,
        pcbdoc=pcbdoc,
        schematic_components=components,
        schematic_nets=nets,
        issues=issues,
        progress=progress,
        ui=ui,
    )

    # 5. Optional raw source documents (--include-source-docs).
    source_documents: list[dict[str, str]] = []
    if include_source_docs:
        _emit_progress(progress, "writing optional source_documents/")
        stem = _safe_filename(input_file.stem, fallback="design")
        src_dir = output_dir / "source_documents"
        src_dir.mkdir(parents=True, exist_ok=True)

        design_json_rel = f"source_documents/{stem}_design.json"
        _write_json(output_dir / design_json_rel, design.to_json(include_indexes=include_indexes))
        source_documents.append({"kind": "design_json", "file": design_json_rel})

        netlist_json_rel = f"source_documents/{stem}_netlist.json"
        _write_json(output_dir / netlist_json_rel, design.to_netlist_json())
        source_documents.append({"kind": "netlist_json", "file": netlist_json_rel})

        netlist_sexpr_rel = f"source_documents/{stem}_netlist.net"
        (output_dir / netlist_sexpr_rel).write_text(
            design.to_kicad_netlist_sexpr(tool="kicad_cruncher", date=""),
            encoding="utf-8",
        )
        source_documents.append({"kind": "netlist_kicad_sexpr", "file": netlist_sexpr_rel})

    # 6. Build review_summary.json, design_review_report.json, README.md, and D0 manifest.
    erc_hints = extract_design_erc_hints(design, netlist, components)
    power_rails = extract_power_rails(netlist, components)
    directives = extract_sheet_directives(design, nets)

    summary_payload = build_design_summary_section(
        definition_id=input_file.stem,
        input_name=input_file.name,
        effective_variant=effective_variant,
        available_variants=available_variants,
        components=components,
        nets=nets,
        sheets=sheets_meta,
        notes_payload=notes_payload,
        bom_relpath="bom.csv",
        notes_relpath="notes.json",
        boards=boards_meta,
        erc_hints=erc_hints,
        power_rails=power_rails,
        directives=directives,
        source_documents=source_documents,
    )
    review_summary_path = output_dir / "review_summary.json"
    _write_json(review_summary_path, summary_payload)

    written_pages = sum(1 for p in report_pages if p.get("status") == "written")
    report_payload: JsonObject = {
        "schema": DESIGN_REVIEW_REPORT_SCHEMA,
        "input": str(input_file),
        "pages": report_pages,
        "totals": {
            "pages": len(report_pages),
            "written": written_pages,
            "unavailable": len(report_pages) - written_pages,
            "errors": sum(int(p.get("errors", 0)) for p in report_pages),
            "warnings": sum(int(p.get("warnings", 0)) for p in report_pages),
            "infos": sum(int(p.get("infos", 0)) for p in report_pages),
        },
    }
    report_path = output_dir / "design_review_report.json"
    _write_json(report_path, report_payload)

    has_unavail_page = any(p.get("status") != "written" for p in report_pages)
    has_unavail_board = any(b.get("status") != "written" for b in boards_meta)
    status_str = "partial" if (has_unavail_page or has_unavail_board) else "complete"

    design_entry: JsonObject = {
        "definition_id": input_file.stem,
        "prefix": "",
        "files": {
            "bom": "bom.csv",
            "notes": "notes.json",
        },
        "sheets": sheets_meta,
        "boards": boards_meta,
    }
    if source_documents:
        design_entry["source_documents"] = source_documents

    manifest: JsonObject = {
        "schema": DESIGN_REVIEW_MANIFEST_D0_SCHEMA,
        "status": status_str,
        "input": str(input_file),
        "root_kind": "design",
        "files": {
            "readme": "README.md",
            "review_summary": "review_summary.json",
            "compilation": "compilation.json",
            "report": "design_review_report.json",
        },
        "designs": [design_entry],
        "issues": issues,
    }

    _emit_progress(progress, "writing design-review manifest and README")
    readme_path = output_dir / "README.md"
    readme_path.write_text(
        _render_readme(input_file=input_file, summary=summary_payload, manifest=manifest),
        encoding="utf-8",
    )
    _validate_design_review_manifest_artifacts(manifest, output_dir)
    manifest_path = output_dir / "design_review_manifest.json"
    _write_json(manifest_path, manifest)

    return DesignReviewBundle(
        output_dir=output_dir,
        review_summary_path=review_summary_path,
        compilation_path=compilation_path,
        bom_path=bom_path,
        notes_path=notes_path,
        report_path=report_path,
        manifest_path=manifest_path,
        readme_path=readme_path,
        manifest=manifest,
        component_count=len(components),
        net_count=len(nets),
        schematic_svgs=sheets_meta,
        pcb_svgs=pcb_svgs,
        source_documents=source_documents,
    )


def cmd_design(args: argparse.Namespace) -> int:
    """Generate a KiCad D0 design review bundle from a project or schematic."""
    from kicad_cruncher.kicad_cruncher_live_ipc import LiveIpcError, live_pcb_read_context

    ui = DesignReviewUI.from_args(args)
    try:
        with live_pcb_read_context(args, client_name="kcr-design", prefer_project=True):
            return _cmd_design_body(args, ui)
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        log.error("Design review live error: %s", exc)
        ui.step_err("Design review live error:", str(exc))
        return 1


def _cmd_design_body(args: argparse.Namespace, ui: DesignReviewUI) -> int:
    raw_file = str(args.file) if args.file else None
    input_file = _resolve_input_file(raw_file)
    if input_file is None:
        return 1
    if not _validate_input_suffix(input_file):
        return 1

    include_indexes = not bool(getattr(args, "no_indexes", False))
    include_source_docs = bool(getattr(args, "include_source_docs", False))
    variant = getattr(args, "variant", None)
    pcbdoc = getattr(args, "pcbdoc", None)
    started = time.perf_counter()

    def progress(message: str) -> None:
        log.info("%s", stage_progress_text(f"Design review: {message}"))

    try:
        output_dir = _resolve_design_output_dir(args.output)
        ui.header(
            input_file,
            output_dir,
            auto_detected=input_file.name if not raw_file else None,
        )
        log.info("%s", stage_start_text(f"Design review: starting bundle for {input_file}"))
        bundle = write_design_review_bundle(
            input_file,
            output_dir,
            variant=variant,
            pcbdoc=pcbdoc,
            include_source_docs=include_source_docs,
            include_indexes=include_indexes,
            progress=progress,
            ui=ui,
        )
    except Exception as exc:
        log.error("Design review generation failed: %s", exc)
        ui.step_err("Design review failed:", str(exc))
        return 1

    elapsed = time.perf_counter() - started
    manifest = bundle.manifest
    designs = manifest.get("designs", [])
    design_entry = designs[0] if isinstance(designs, list) and designs else {}
    boards_list = design_entry.get("boards", []) if isinstance(design_entry, dict) else []
    written_pages = sum(1 for s in bundle.schematic_svgs if s.get("status") == "written")
    total_errors = sum(1 for s in bundle.schematic_svgs if s.get("status") != "written")
    written_boards = sum(
        1 for b in boards_list if isinstance(b, dict) and b.get("status") == "written"
    )
    issues_raw = manifest.get("issues", [])
    issues = [str(item) for item in issues_raw] if isinstance(issues_raw, list) else []

    ui.summary(
        root_kind=str(manifest.get("root_kind", "design")),
        status=str(manifest.get("status", "complete")),
        elapsed_s=elapsed,
        output_root=bundle.output_dir,
        manifest_path="design_review_manifest.json",
        written_pages=written_pages,
        total_pages=len(bundle.schematic_svgs),
        total_errors=total_errors,
        total_warnings=0,
        written_boards=written_boards,
        total_boards=len(boards_list),
        total_pcb_plots=len(bundle.pcb_svgs),
        issues=issues,
    )
    log.info(
        "%s",
        stage_done_text(
            "Design review: "
            f"{bundle.component_count} components, {bundle.net_count} nets, "
            f"{len(bundle.schematic_svgs)} schematic SVGs, {len(bundle.pcb_svgs)} PCB SVGs "
            f"-> {bundle.readme_path} in {elapsed:.2f}s"
        ),
    )
    return 0


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    """Register the design command parser."""
    design_parser = subparsers.add_parser(
        "design",
        aliases=["design-review", "dr"],
        help="generate an agent-first KiCad design review bundle",
        description=(
            "Generate a clean, agent-first KiCad design review bundle (D0 layout) "
            "from .kicad_pro or .kicad_sch files. Emits review_summary.json, bom.csv, "
            "notes.json, compilation.json, clean black-and-white schematic SVGs with "
            "SVG-space .layout.json bounding-box sidecars, and PCB artifacts "
            "(pnp.csv, board_summary.json, routing_context.json, copper-layer SVGs)."
        ),
        epilog=(
            "Examples:\n"
            "  kcr dr                                    # Auto-detect one .kicad_pro in CWD\n"
            "  kcr dr project.kicad_pro\n"
            "  kcr dr project.kicad_pro -o output/review --variant RevB\n"
            "  kcr dr project.kicad_pro --include-source-docs\n"
            "  kcr dr schematic.kicad_sch"
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    design_parser.add_argument(
        "file",
        nargs="?",
        help="KiCad project or schematic file; optional when one .kicad_pro is in CWD",
    )
    design_parser.add_argument(
        "-o",
        "--output",
        type=Path,
        help="output directory (default: ./output/design_review)",
    )
    design_parser.add_argument(
        "--variant",
        default=None,
        help="KiCad build variant name for BOM/PnP/component fitted resolution",
    )
    design_parser.add_argument(
        "--doc",
        "--pcbdoc",
        dest="pcbdoc",
        default=None,
        help="select a specific .kicad_pcb file to include in pcb/",
    )
    design_parser.add_argument(
        "--include-source-docs",
        action="store_true",
        help="also export raw design JSON, netlist JSON, and .net under source_documents/",
    )
    design_parser.add_argument(
        "--no-indexes",
        action="store_true",
        help="exclude lookup indexes from raw design JSON when --include-source-docs is set",
    )
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(
        design_parser,
        live_help="Read the open KiCad PCB snapshot over IPC into the design review bundle",
    )
    design_parser.add_argument(
        "--no-color",
        action="store_true",
        default=argparse.SUPPRESS,
        help="disable ANSI colors and animated spinners",
    )
    design_parser.set_defaults(handler=cmd_design)
    return design_parser
