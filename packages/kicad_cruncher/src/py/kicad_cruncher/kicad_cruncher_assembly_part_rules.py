"""Which parts go to Geometer, which are drawn from their pads, and which are left out.

The assembly part rules (plan kcr-toon-svg, step 17, owner 2026-11-25). For each
footprint with a designator the first rule that applies decides:

a. a visible 3D model (a model entry not marked ``hide``): no entry; Geometer;
b. no visible model and an Edge.Cuts graphic in the footprint: excluded;
c. the ``board_only`` attribute: excluded;
d. no pads at all: excluded;
e. copper pads with one distinct pad number, or no copper pads and one or more
   non-plated holes: ``pad_shape``;
f. otherwise (several distinct copper pad numbers): ``pad_bounds``.

An excluded part is ``projection: "none"`` with ``show_designator: false``. A
designator shared by several parts takes its first part's rule, in board file
order. The heuristics only write the generated config (pcb-svg) or apply the
same entries in memory (Toon); the config alone drives the drawing.
"""

from __future__ import annotations

import json
from typing import Any

from .kicad_cruncher_pcb_board_occlusion import reference_value, tag

EDGE_CUTS = "edge_cuts"
BOARD_ONLY = "board_only"
NO_PADS = "no_pads"
PAD_SHAPE = "pad_shape"
PAD_BOUNDS = "pad_bounds"
# The generated config's groups, in order, with the comment before each.
RULES = (
    (EDGE_CUTS, "Excluded: no 3D model; the footprint draws on Edge.Cuts (board template)"),
    (BOARD_ONLY, "Excluded: board_only (not in the schematic)"),
    (NO_PADS, "Excluded: no pads and no 3D model"),
    (PAD_SHAPE, "No 3D model; one pad or holes only: outline in the pad's shape"),
    (PAD_BOUNDS, "No 3D model; several pads: box around all pads and holes"),
)
_EXCLUDED = {"projection": "none", "show_designator": False}
ENTRIES: dict[str, dict[str, object]] = {
    EDGE_CUTS: _EXCLUDED,
    BOARD_ONLY: _EXCLUDED,
    NO_PADS: _EXCLUDED,
    PAD_SHAPE: {"projection": "pad_shape"},
    PAD_BOUNDS: {"projection": "pad_bounds"},
}
_ENTRY_TEXT = {
    EDGE_CUTS: '{ "projection": "none", "show_designator": false }',
    BOARD_ONLY: '{ "projection": "none", "show_designator": false }',
    NO_PADS: '{ "projection": "none", "show_designator": false }',
    PAD_SHAPE: '{ "projection": "pad_shape" }',
    PAD_BOUNDS: '{ "projection": "pad_bounds" }',
}
_GRAPHIC_KINDS = ("lines", "arcs", "rects", "circles", "polys")


def _edge_cuts_curve(footprint: Any) -> bool:
    """Whether the footprint has an ``fp_curve`` on Edge.Cuts.

    KiCad Monkey's Python ``Footprint`` keeps Bezier curves only in its source
    form (``_raw_sexp``, as ``unsupported_footprint_graphic_kinds`` reads them).
    """
    from kicad_monkey.kicad_base import find_element, unquote_string

    for child in getattr(footprint, "_raw_sexp", None) or ():
        if isinstance(child, list) and child and child[0] == "fp_curve":
            layer = find_element(child, "layer")
            if layer and len(layer) > 1 and unquote_string(layer[1]) == "Edge.Cuts":
                return True
    return False


def part_rule(footprint: Any) -> str | None:
    """The rule a footprint takes, or ``None`` when it has a visible 3D model."""
    if any(not getattr(model, "hidden", False) for model in footprint.models or ()):
        return None
    if _edge_cuts_curve(footprint) or any(
        str(getattr(item, "layer", "")) == "Edge.Cuts"
        for kind in _GRAPHIC_KINDS
        for item in getattr(footprint, "fp_" + kind, None) or ()
    ):
        return EDGE_CUTS
    if "board_only" in (getattr(footprint, "attr", None) or ()):
        return BOARD_ONLY
    pads: list[Any] = list(footprint.pads or [])
    if not pads:
        return NO_PADS
    numbers = {
        str(pad.number or "")
        for pad in pads
        if tag(pad.pad_type) != "np_thru_hole"
        and any(str(layer).endswith(".Cu") for layer in pad.layers)
    }
    holes = any(tag(pad.pad_type) == "np_thru_hole" for pad in pads)
    if len(numbers) == 1 or (not numbers and holes):
        return PAD_SHAPE
    return PAD_BOUNDS


def part_rules(pcb: Any) -> dict[str, str]:
    """Each designator's rule, from its first part in board file order; no visible model only.

    A footprint with no Reference value gets no entry, as Rust.
    """
    rules: dict[str, str | None] = {}
    for footprint in pcb.footprints:
        designator = reference_value(footprint)
        if designator and designator not in rules:
            rules[designator] = part_rule(footprint)
    return {designator: rule for designator, rule in rules.items() if rule is not None}


def component_entries(pcb: Any) -> dict[str, dict[str, object]]:
    """The generated ``components`` entries, as dicts, in the generated config's order."""
    rules = part_rules(pcb)
    return {
        designator: dict(ENTRIES[rule])
        for rule, _comment in RULES
        for designator, found in rules.items()
        if found == rule
    }


def components_jsonc(pcb: Any) -> str:
    """The generated config's ``components`` member, two-space indented, no trailing comma.

    One ``//`` comment line before each non-empty group, groups in rule order,
    each group in board file order; ``"components": {}`` when nothing is generated.
    """
    rules = part_rules(pcb)
    lines: list[str] = []
    for rule, comment in RULES:
        members = [designator for designator, found in rules.items() if found == rule]
        if members:
            lines.append(f"    // {comment}")
            lines.extend(
                f"    {json.dumps(designator, ensure_ascii=False)}: {_ENTRY_TEXT[rule]},"
                for designator in members
            )
    if not lines:
        return '  "components": {}'
    last = max(index for index, line in enumerate(lines) if not line.lstrip().startswith("//"))
    lines[last] = lines[last].removesuffix(",")
    return "\n".join(['  "components": {', *lines, "  }"])


__all__ = ["RULES", "component_entries", "components_jsonc", "part_rule", "part_rules"]
