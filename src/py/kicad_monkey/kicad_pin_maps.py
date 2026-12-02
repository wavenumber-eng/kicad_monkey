"""KiCad v11 (20260622 / 20260629) escaped stacked pin notation and pin-to-pad maps.

Calibrated directly against KiCad 10.99 / 11.0 source:
- ``common/string_utils.cpp`` (``ExpandStackedPinNotation``, ``UnescapeStackedPinItem``)
- ``eeschema/sch_pin.cpp`` (``SCH_PIN::GetEffectivePadNumber``)
- ``eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp``
  (``parseAssociatedFootprints``, ``parsePinMaps``, ``parsePinMapOverride``)
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Mapping, Optional, Tuple

from .kicad_base import unquote_string
from .kicad_sexp_preserve import SexpReader, append_unclaimed
from .kicad_sexpr import QuotedString

_STACKED_SPECIAL_CHARS = frozenset(("[", "]", ",", "-", "\\"))


def _is_escape_at(text: str, idx: int) -> bool:
    return text[idx] == "\\" and idx + 1 < len(text) and text[idx + 1] in _STACKED_SPECIAL_CHARS


def _split_stacked_pin_items(inner: str) -> List[str]:
    parts: List[str] = []
    cur: List[str] = []
    i = 0
    n = len(inner)
    while i < n:
        if _is_escape_at(inner, i):
            cur.append(inner[i])
            cur.append(inner[i + 1])
            i += 2
        elif inner[i] == ",":
            parts.append("".join(cur))
            cur = []
            i += 1
        else:
            cur.append(inner[i])
            i += 1
    parts.append("".join(cur))
    return parts


def _find_unescaped(text: str, target: str) -> int:
    i = 0
    n = len(text)
    while i < n:
        if _is_escape_at(text, i):
            i += 2
        elif text[i] == target:
            return i
        else:
            i += 1
    return -1


def unescape_stacked_pin_item(item: str) -> str:
    """Strip backslash escapes before ``[ ] , - \\``; leave other backslashes literal."""
    out: List[str] = []
    i = 0
    n = len(item)
    while i < n:
        if _is_escape_at(item, i):
            out.append(item[i + 1])
            i += 2
        else:
            out.append(item[i])
            i += 1
    return "".join(out)


def _parse_alpha_numeric_pin(pin_num: str) -> Tuple[str, int]:
    if not pin_num:
        return "", -1
    num_start = len(pin_num)
    for i in range(len(pin_num) - 1, -1, -1):
        if not pin_num[i].isdigit():
            num_start = i + 1
            break
        if i == 0:
            num_start = 0
    if num_start < len(pin_num):
        try:
            return pin_num[:num_start], int(pin_num[num_start:])
        except ValueError:
            return pin_num, -1
    return pin_num, -1


def expand_stacked_pin_notation(pin_name: str) -> Tuple[List[str], bool]:
    """Mirror KiCad v11 ``ExpandStackedPinNotation`` with backslash-escape support."""
    if not pin_name:
        return [pin_name], True
    has_open = "[" in pin_name
    has_close = "]" in pin_name
    if has_open or has_close:
        if not (pin_name.startswith("[") and pin_name.endswith("]")):
            return [pin_name], False
    if not (pin_name.startswith("[") and pin_name.endswith("]")):
        return [pin_name], True

    inner = pin_name[1:-1]
    expanded: List[str] = []
    for raw_part in _split_stacked_pin_items(inner):
        part = raw_part.strip()
        if not part:
            continue
        dash_pos = _find_unescaped(part, "-")
        if dash_pos < 0:
            expanded.append(unescape_stacked_pin_item(part))
            continue
        start_txt = unescape_stacked_pin_item(part[:dash_pos]).strip()
        end_txt = unescape_stacked_pin_item(part[dash_pos + 1 :]).strip()
        sp, sv = _parse_alpha_numeric_pin(start_txt)
        ep, ev = _parse_alpha_numeric_pin(end_txt)
        if sp != ep or sv == -1 or ev == -1 or sv > ev:
            return [pin_name], False
        for ii in range(sv, ev + 1):
            expanded.append(f"{sp}{ii}" if sp else f"{ii}")

    if not expanded:
        return [pin_name], False
    return expanded, True


def str_num_cmp(a: str, b: str) -> int:
    """Natural-order string compare matching KiCad ``StrNumCmp`` (case-sensitive)."""
    i = 0
    j = 0
    na = len(a)
    nb = len(b)
    while i < na and j < nb:
        c1 = a[i]
        c2 = b[j]
        if c1.isdigit() and c2.isdigit():
            n1 = 0
            while i < na and a[i].isdigit():
                n1 = n1 * 10 + (ord(a[i]) - ord("0"))
                i += 1
            n2 = 0
            while j < nb and b[j].isdigit():
                n2 = n2 * 10 + (ord(b[j]) - ord("0"))
                j += 1
            if n1 < n2:
                return -1
            if n1 > n2:
                return 1
            c1 = a[i] if i < na else "\x00"
            c2 = b[j] if j < nb else "\x00"
        if c1 < c2:
            return -1
        if c1 > c2:
            return 1
        if i < na:
            i += 1
        if j < nb:
            j += 1
    if i == na and j < nb:
        return -1
    if i < na and j == nb:
        return 1
    return 0


def summarize_stacked_pin_notation(pin_name: str) -> Tuple[str, int, bool]:
    """Mirror KiCad ``SummarizeStackedPinNotation`` -> ``(smallest, count, valid)``."""
    if len(pin_name) < 2 or not (pin_name.startswith("[") and pin_name.endswith("]")):
        valid = ("[" not in pin_name) and ("]" not in pin_name)
        return pin_name, 1, valid

    inner = pin_name[1:-1]
    smallest = ""
    count = 0
    for raw_part in _split_stacked_pin_items(inner):
        part = raw_part.strip()
        if not part:
            continue
        dash_pos = _find_unescaped(part, "-")
        if dash_pos < 0:
            candidate = unescape_stacked_pin_item(part)
            span = 0
        else:
            start_txt = unescape_stacked_pin_item(part[:dash_pos]).strip()
            end_txt = unescape_stacked_pin_item(part[dash_pos + 1 :]).strip()
            sp, sv = _parse_alpha_numeric_pin(start_txt)
            ep, ev = _parse_alpha_numeric_pin(end_txt)
            if sp != ep or sv == -1 or ev == -1 or sv > ev:
                return pin_name, 1, False
            candidate = f"{sp}{sv}" if sp else f"{sv}"
            span = ev - sv
        if count == 0 or str_num_cmp(candidate, smallest) < 0:
            smallest = candidate
        count += span + 1

    if count == 0:
        return pin_name, 1, False
    return smallest, count, True


def is_stacked_pin_notation(pin_name: str) -> bool:
    """Return True when ``pin_name`` is valid ``[...]`` notation with >= 2 logical pins."""
    if not (pin_name.startswith("[") and pin_name.endswith("]")):
        return False
    _, count, valid = summarize_stacked_pin_notation(pin_name)
    return valid and count >= 2


STACKED_PIN_NUMBER_DISPLAY_MODES = (
    "all",
    "first",
    "first_and_icon",
    "first_and_count",
    "icon_only",
)


def summarize_stacked_pin_for_display(
    pin_number: str,
    number_display: Optional[str],
) -> Optional[Tuple[str, str]]:
    """Mirror KiCad ``SummarizeStackedPinForDisplay`` -> ``(head, tail)`` or ``None``."""
    if number_display not in ("first_and_icon", "first_and_count", "icon_only"):
        return None
    if not (pin_number.startswith("[") and pin_number.endswith("]")):
        return None
    first, count, valid = summarize_stacked_pin_notation(pin_number)
    if not valid or count < 2:
        return None
    if number_display == "icon_only":
        return ("", "")
    if number_display == "first_and_icon":
        return (first, "")
    return (first, str(count))


def format_stacked_pin_display(
    pin_number: str,
    number_display: Optional[str] = None,
) -> str:
    """Format a pin number for display, honoring KiCad v11 ``number_display`` modes."""
    if not (pin_number.startswith("[") and pin_number.endswith("]")):
        return pin_number
    if number_display == "first":
        first, _, valid = summarize_stacked_pin_notation(pin_number)
        if valid:
            return first
    else:
        summary = summarize_stacked_pin_for_display(pin_number, number_display)
        if summary is not None:
            return summary[0]
    inner = pin_number[1:-1]
    items = [unescape_stacked_pin_item(part.strip()) for part in _split_stacked_pin_items(inner)]
    non_empty = [item for item in items if item]
    if not non_empty:
        return pin_number
    return "[" + ",".join(non_empty) + "]"


_STACK_ICON_MAX_SIZE_NM = 1_500_000
_DEFAULT_PIN_NUM_SIZE_NM = 1_270_000


def stacked_pin_icon_size_nm(num_text_size_nm: int, name_text_size_nm: int) -> int:
    """Mirror KiCad ``StackedPinIconSize`` (`eeschema/sch_pin.cpp:52-65`)."""
    size = num_text_size_nm
    if size <= 0:
        size = name_text_size_nm
    if size <= 0:
        size = _DEFAULT_PIN_NUM_SIZE_NM
    return min(size, _STACK_ICON_MAX_SIZE_NM)


def stacked_pin_icon_extents_nm(icon_size_nm: int) -> Tuple[int, int]:
    """Mirror KiCad ``StackedPinIconExtents`` (`eeschema/sch_pin.cpp:68-74`)."""
    thickness = max(icon_size_nm // 8, 1)
    pitch = (icon_size_nm * 3) // 10
    return (icon_size_nm * 4) // 5, 2 * pitch + thickness


def stacked_pin_icon_bars_nm(
    center_x: int,
    center_y: int,
    icon_size_nm: int,
    *,
    vertical: bool,
) -> List[Tuple[int, int, int, int]]:
    """Mirror KiCad ``BuildStackedPinIconBars`` -> list of ``(x1, y1, x2, y2)`` rects."""
    thickness = max(icon_size_nm // 8, 1)
    pitch = (icon_size_nm * 3) // 10
    length = (icon_size_nm * 4) // 5
    bars: List[Tuple[int, int, int, int]] = []
    for bar in (-1, 0, 1):
        if vertical:
            cx = center_x + bar * pitch
            x1 = cx - thickness // 2
            y1 = center_y - length // 2
            bars.append((x1, y1, x1 + thickness, y1 + length))
        else:
            cy = center_y + bar * pitch
            x1 = center_x - length // 2
            y1 = cy - thickness // 2
            bars.append((x1, y1, x1 + length, y1 + thickness))
    return bars


def _measure_stroke_text_width_nm(text: str, size_nm: int) -> int:
    if not text or size_nm <= 0:
        return 0
    from .kicad_stroke_font import get_renderer

    return int(round(get_renderer()._calculate_text_width(text) * size_nm))


@dataclass(frozen=True)
class StackedPinSummaryLayout:
    extents_x: int
    extents_y: int
    head_start: int
    icon_center: int
    tail_start: int
    tail_size: int
    tail_drop: int
    outward_shift: int


def layout_stacked_pin_summary_nm(
    head: str,
    tail: str,
    text_size_nm: int,
    icon_size_nm: int,
    pin_length_nm: int,
) -> StackedPinSummaryLayout:
    """Mirror KiCad ``LayoutStackedPinSummary`` (`eeschema/sch_pin.cpp:121-161`)."""
    icon_w, icon_h = stacked_pin_icon_extents_nm(icon_size_nm)
    head_gap = icon_size_nm // 4
    tail_gap = icon_size_nm // 8
    tail_size = max((text_size_nm * 3) // 5, 0)

    head_w = _measure_stroke_text_width_nm(head, text_size_nm) if (head and text_size_nm > 0) else 0
    head_h = text_size_nm if head_w > 0 else 0
    tail_w = _measure_stroke_text_width_nm(tail, tail_size) if (tail and tail_size > 0) else 0
    tail_h = tail_size if tail_w > 0 else 0

    head_span = (head_w + head_gap) if head_w > 0 else 0
    tail_span = (tail_w + tail_gap) if tail_w > 0 else 0
    width = head_span + icon_w + tail_span

    eff_tail_size = tail_size if tail_w > 0 else 0
    tail_drop = (text_size_nm // 5) if tail_w > 0 else 0
    tail_reach = (2 * (tail_drop + tail_h // 2)) if tail_w > 0 else 0

    extents_y = max(head_h, icon_h, text_size_nm, tail_reach)
    head_start = -(width // 2)
    icon_center = head_start + head_span + icon_w // 2
    tail_start = head_start + head_span + icon_w + tail_gap
    outward_shift = max((width - pin_length_nm) // 2, 0)
    return StackedPinSummaryLayout(
        extents_x=width,
        extents_y=extents_y,
        head_start=head_start,
        icon_center=icon_center,
        tail_start=tail_start,
        tail_size=eff_tail_size,
        tail_drop=tail_drop,
        outward_shift=outward_shift,
    )


@dataclass
class AssociatedFootprint:
    """One ``(footprint "<lib_id>" [(map "<name>")])`` entry under ``(associated_footprints ...)``."""

    footprint_lib_id: str = ""
    map_name: str = ""
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> "AssociatedFootprint":
        fp_id = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)
        map_elem = reader.take_last("map")
        map_name = unquote_string(map_elem[1]) if map_elem and len(map_elem) > 1 else ""
        return cls(
            footprint_lib_id=fp_id,
            map_name=map_name,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        res: list = ["footprint", QuotedString(self.footprint_lib_id)]
        if self.map_name:
            res.append(["map", QuotedString(self.map_name)])
        append_unclaimed(res, self._unknown_sexp)
        return res


@dataclass
class PinMap:
    """One ``(pin_map "<name>" (entry "<pin>" "<pad>") ...)`` table under ``(pin_maps ...)``."""

    name: str = ""
    entries: List[Tuple[str, str]] = field(default_factory=list)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    def get_pad(self, pin_number: str) -> Optional[str]:
        for pin, pad in self.entries:
            if pin == pin_number:
                return pad
        return None

    @classmethod
    def from_sexp(cls, sexp: list) -> "PinMap":
        name = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)
        entries: List[Tuple[str, str]] = []
        for entry_elem in reader.take_all("entry"):
            pin = unquote_string(entry_elem[1]) if len(entry_elem) > 1 else ""
            pad = unquote_string(entry_elem[2]) if len(entry_elem) > 2 else ""
            entries.append((pin, pad))
        return cls(name=name, entries=entries, _unknown_sexp=reader.remaining())

    def to_sexp(self) -> list:
        res: list = ["pin_map", QuotedString(self.name)]
        for pin, pad in self.entries:
            res.append(["entry", QuotedString(pin), QuotedString(pad)])
        append_unclaimed(res, self._unknown_sexp)
        return res


@dataclass
class PinMapOverride:
    """``(pin_map_override (mode ...) [(map "<name>")] [(edit "<pin>" "<pad>") ...])``."""

    mode: str = "library_default"  # library_default | named_map | identity | delegate
    map_name: str = ""
    edits: List[Tuple[str, str]] = field(default_factory=list)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> "PinMapOverride":
        reader = SexpReader(sexp, start_index=1)
        mode_elem = reader.take_last("mode")
        mode = unquote_string(mode_elem[1]) if mode_elem and len(mode_elem) > 1 else "library_default"
        map_elem = reader.take_last("map")
        map_name = unquote_string(map_elem[1]) if map_elem and len(map_elem) > 1 else ""
        edits: List[Tuple[str, str]] = []
        for edit_elem in reader.take_all("edit"):
            pin = unquote_string(edit_elem[1]) if len(edit_elem) > 1 else ""
            pad = unquote_string(edit_elem[2]) if len(edit_elem) > 2 else ""
            edits.append((pin, pad))
        return cls(
            mode=mode,
            map_name=map_name,
            edits=edits,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        res: list = ["pin_map_override", ["mode", self.mode]]
        if self.map_name:
            res.append(["map", QuotedString(self.map_name)])
        for pin, pad in self.edits:
            res.append(["edit", QuotedString(pin), QuotedString(pad)])
        append_unclaimed(res, self._unknown_sexp)
        return res


def _effective_lib_pin_maps(
    lib_symbol: Any,
    lib_symbols_map: Optional[Mapping[str, Any]] = None,
) -> Tuple[List[AssociatedFootprint], List[PinMap]]:
    if lib_symbol is None:
        return [], []
    assocs = list(getattr(lib_symbol, "associated_footprints", None) or ())
    pmaps = list(getattr(lib_symbol, "pin_maps", None) or ())
    if (not assocs or not pmaps) and lib_symbols_map:
        visited: set[str] = {str(getattr(lib_symbol, "name", ""))}
        cur = lib_symbol
        while getattr(cur, "extends", None):
            parent_name = str(cur.extends)
            if parent_name in visited:
                break
            visited.add(parent_name)
            parent = lib_symbols_map.get(parent_name)
            if parent is None and ":" in str(getattr(cur, "name", "")):
                prefix = str(cur.name).split(":", 1)[0]
                parent = lib_symbols_map.get(f"{prefix}:{parent_name}")
            if parent is None:
                break
            if not assocs:
                assocs = list(getattr(parent, "associated_footprints", None) or ())
            if not pmaps:
                pmaps = list(getattr(parent, "pin_maps", None) or ())
            if assocs and pmaps:
                break
            cur = parent
    return assocs, pmaps


def resolve_effective_pad_number(
    pin_number: str,
    lib_symbol: Any,
    footprint_lib_id: str,
    *,
    symbol_override: Optional[PinMapOverride] = None,
    variant_override: Optional[PinMapOverride] = None,
    lib_symbols_map: Optional[Mapping[str, Any]] = None,
) -> str:
    """Resolve effective physical pad string matching KiCad ``SCH_PIN::GetEffectivePadNumber``."""
    ovr = variant_override if variant_override is not None else symbol_override
    mode = ovr.mode if ovr is not None else "library_default"
    if mode == "identity":
        return pin_number

    assocs, pin_maps = _effective_lib_pin_maps(lib_symbol, lib_symbols_map)
    maps_by_name = {pm.name: pm for pm in pin_maps}

    active_map: Optional[PinMap] = None
    if mode == "named_map" and ovr is not None and ovr.map_name:
        active_map = maps_by_name.get(ovr.map_name)

    if active_map is None and footprint_lib_id:
        for assoc in assocs:
            if assoc.footprint_lib_id == footprint_lib_id and assoc.map_name:
                active_map = maps_by_name.get(assoc.map_name)
                break

    if ovr is not None:
        for edit_pin, edit_pad in ovr.edits:
            if edit_pin == pin_number:
                return edit_pad

    if active_map is not None:
        mapped = active_map.get_pad(pin_number)
        if mapped is not None:
            return mapped

    return pin_number
