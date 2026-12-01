"""Public authored graphic options not represented by legacy SVG DTO fields.

Source acquisition stays in Monkey; downstream mappers never inspect syntax
to guess whether a round corner, mask expansion or layer set was authored.
The native equivalent is the corresponding PcbGraphic optional fields.
"""
from dataclasses import dataclass

from .kicad_base import find_element, get_value


@dataclass(frozen=True)
class GraphicSourceOptions:
    radius: float | None = None
    solder_mask_margin: float | None = None
    locked: bool = False
    has_layers: bool = False
    fill: str | None = None
    stroke_width: float | None = None
    has_net: bool = False
    has_at: bool = False
    has_border: bool = False
    has_text: bool = False
    extra_declarations: tuple[str, ...] = ()


_VIA_BARE_TOKENS = {"blind", "buried", "micro", "locked"}


def _graphic_locked(source):
    """Replay parsePCB_SHAPE's legacy flag and ordered maybe-absent bools.

    Routing and vias take the legacy bare flag anywhere; a via's flag may
    also precede a bare via token (KiCad 10.0.8 parsePCB_VIA,
    pcb_io_kicad_sexpr_parser.cpp:7549-7559), as native ``via_locked`` reads it.
    """
    locked = False
    via = source[0] == "via"
    routing = via or source[0] in {"segment", "arc"}
    for index, declaration in enumerate(source[1:], 1):
        if type(declaration) is str and declaration == "locked":
            following = source[index + 1] if index + 1 < len(source) else None
            if via and type(following) is str and following in _VIA_BARE_TOKENS:
                pass
            elif routing and not isinstance(following, list):
                raise ValueError("graphic routing bare locked must precede a declaration")
            if not routing and index != 1:
                raise ValueError("graphic bare locked token must precede its geometry")
            locked = True
        elif isinstance(declaration, list) and declaration and declaration[0] == "locked":
            if len(declaration) == 1:
                if source[0] == "gr_text":
                    raise ValueError("graphic text locked requires one yes/no/true/false token")
                locked = True
            elif (len(declaration) == 2 and type(declaration[1]) is str
                  and declaration[1] in {"yes", "true", "no", "false"}):
                locked = declaration[1] in {"yes", "true"}
            else:
                raise ValueError("graphic locked requires an empty form or one yes/no/true/false token")
    return locked


def _board_text_source_value(source):
    """Read parsePCB_TEXT's value after its optional leading legacy flag."""
    _graphic_locked(source)
    index = 2 if len(source) > 1 and type(source[1]) is str and source[1] == "locked" else 1
    if len(source) <= index or isinstance(source[index], list):
        raise ValueError("board text requires a scalar text value")
    return source[index]


def graphic_source_options(graphic):
    source = getattr(graphic, "_raw_sexp", None)
    if source is None:
        return GraphicSourceOptions(fill=getattr(getattr(graphic, "fill", None), "value", None),
            stroke_width=getattr(getattr(graphic, "stroke", None), "width", None))
    radius, margin = get_value(source, "radius"), get_value(source, "solder_mask_margin")
    locked = _graphic_locked(source)
    fill = get_value(source, "fill")
    stroke = find_element(source, "stroke")
    width = get_value(stroke, "width") if stroke is not None else get_value(source, "width")
    known = {"start", "mid", "end", "center", "pts", "stroke", "width", "fill", "layer",
             "layers", "uuid", "tstamp", "locked", "net", "at", "border", "text",
             "radius", "solder_mask_margin", "effects", "render_cache", "hide"}
    if source[0] not in {"gr_text", "gr_text_box", "fp_text", "fp_text_box"}:
        known.difference_update({"effects", "render_cache", "hide"})
    if source[0] in {"segment", "arc"}:
        known = {"start", "end", "width", "layer", "layers", "net", "uuid", "tstamp",
                 "locked", "solder_mask_margin"}
        if source[0] == "arc":
            known.add("mid")
    extra = []
    for declaration in source[1:]:
        if not isinstance(declaration, list) or not declaration:
            continue
        name = str(declaration[0])
        if name not in known:
            extra.append(name)
        elif name == "stroke":
            extra.extend("stroke." + str(field[0]) for field in declaration[1:]
                         if isinstance(field, list) and field and field[0] not in {"width", "type"})
        elif name == "effects":
            for field in declaration[1:]:
                raw_token = field[0] if isinstance(field, list) and field else field
                token = str(raw_token)
                if type(raw_token) is not str or token not in {"font", "justify", "hide"}:
                    extra.append("effects." + token)
                elif isinstance(field, list) and token == "font":
                    for font_field in field[1:]:
                        raw_token = font_field[0] if isinstance(font_field, list) and font_field else font_field
                        font_token = str(raw_token)
                        if type(raw_token) is not str or font_token not in {"face", "size", "line_spacing", "thickness", "bold", "italic"}:
                            extra.append("effects.font." + font_token)
                elif isinstance(field, list) and token == "justify":
                    for value in field[1:]:
                        raw_token = value[0] if isinstance(value, list) and value else value
                        value = str(raw_token)
                        if type(raw_token) is not str or value not in {"left", "right", "top", "bottom", "mirror"}:
                            extra.append("effects.justify." + value)
    return GraphicSourceOptions(
        radius=float(radius) if radius is not None else None,
        solder_mask_margin=float(margin) if margin is not None else None,
        locked=locked,
        has_layers=find_element(source, "layers") is not None,
        fill=str(fill) if fill is not None else None,
        stroke_width=float(width) if width is not None else None,
        has_net=find_element(source, "net") is not None,
        has_at=find_element(source, "at") is not None,
        has_border=find_element(source, "border") is not None,
        has_text=find_element(source, "text") is not None,
        extra_declarations=tuple(extra))


def effective_graphic_fill(kind, layer, options):
    """Mirror native PcbGraphic.effective_fill_for_layer's legacy defaults."""
    if options.fill is not None:
        return options.fill
    import math
    width = (options.stroke_width or 0) * 1e6
    zero_width = math.floor(abs(width) + 0.5) == 0
    return "solid" if (kind in {"fp_rect", "fp_circle", "gr_rect", "gr_circle"} and zero_width or
                       kind in {"fp_poly", "gr_poly"} and layer != "Edge.Cuts") else "none"


def unsupported_footprint_graphic_kinds(footprint):
    """Expose acquired native-recognized families absent from Python DTOs."""
    return tuple(child[0] for child in getattr(footprint, "_raw_sexp", []) or []
                 if isinstance(child, list) and child and child[0] == "fp_curve")


def board_graphic_index(board, graphic):
    """Return an immutable acquired graphic's index in owning board order.

    The native PcbView graphics collection counts these exact Source families;
    typed Python collections are grouped and do not retain that interleaving.
    Constructed, detached, duplicated or edited objects lack this proof.
    """
    families = {"gr_text", "gr_text_box", "gr_line", "gr_rect", "gr_arc", "gr_circle", "gr_poly", "gr_curve"}
    source = getattr(board, "_raw_sexp", None)
    raw = getattr(graphic, "_raw_sexp", None)
    if source is None or raw is None or not raw or raw[0] not in families:
        raise ValueError("board graphic index requires acquired Source membership")
    collection = getattr(board, raw[0] + "s", ())
    if sum(item is graphic for item in collection) != 1:
        raise ValueError("board graphic index requires one exact typed Source member")
    rows = [row for row in source if isinstance(row, list) and row and row[0] in families]
    matches = [index for index, row in enumerate(rows) if row is raw]
    if len(matches) != 1:
        raise ValueError("board graphic index requires one exact acquired Source form")
    original = type(graphic).from_sexp(raw)
    if graphic.to_sexp() != original.to_sexp():
        raise ValueError("board graphic index refuses changed acquired Source fields")
    return matches[0]
