"""Read source-ordered, exact-name effective footprint primary fields.

Original property/text collections remain authored records. These operations
return copies; they do not serialize source or mutate a footprint. Graphic
capability failures are independent of the exact scalar value operation.
"""

from __future__ import annotations

import copy
import hashlib
import math

from ._api_markers import public_api
from .kicad_base import find_element, get_at, get_value, unquote_string
from .kicad_footprint_transform import FootprintTransform
from .kicad_fp_text import FpText
from .kicad_property import Property
from .kicad_sexpr import QuotedString

_PRIMARY = ("Reference", "Value", "Description")
_LEGACY = {"reference": "Reference", "value": "Value"}


@public_api
class FootprintPrimaryFieldCapabilityError(ValueError):
    """Bounded source interpretation is unavailable; authored records survive."""


def _selected_source(footprint):
    raw = getattr(footprint, "_raw_sexp", None)
    if raw is None:
        return None
    selected = []
    for item in raw[1:]:
        if not isinstance(item, list) or not item:
            continue
        if item[0] in {"version", "at", "transform", "layer", "property", "fp_text"}:
            selected.append(item)
    return selected


def _capture_primary_source_snapshot(footprint, *, file_version=None):
    """Source acquisition hook; private state is never a public/wire field."""
    footprint._primary_read_snapshot = (_read_signature(footprint), file_version)


def _read_signature(footprint):
    return hashlib.sha256(
        repr(_selected_source(footprint)).encode("utf-8", "surrogatepass")
    ).hexdigest()


def _source_version(footprint):
    snapshot = getattr(footprint, "_primary_read_snapshot", None)
    if snapshot is not None and snapshot[1] is not None:
        return snapshot[1]
    raw = getattr(footprint, "_raw_sexp", None)
    if raw is not None and find_element(raw, "version") is not None:
        return int(get_value(raw, "version"))
    return None


def _primary_property_name(footprint, name):
    if name in _PRIMARY:
        return name
    if name == "ki_description":
        version = _source_version(footprint)
        if version is None or version <= 0:
            raise FootprintPrimaryFieldCapabilityError(
                "legacy description classification needs source version context"
            )
        if version < 20230620:
            return "Description"
    return None


@public_api
def footprint_primary_property_name(footprint, property_index):
    """Read the exact standard role of one original property declaration.

    Legacy ki_description is a Description scalar only before 20230620.
    Original property names and collections remain unchanged.
    """
    footprint_text_source_order(footprint)
    if not isinstance(property_index, int) or property_index < 0:
        raise ValueError("primary property index is absent")
    try:
        name = footprint.properties[property_index].name
    except IndexError as error:
        raise ValueError("primary property index is absent") from error
    return _primary_property_name(footprint, name)


def _primary_property_names(footprint):
    """Every property's ``footprint_primary_property_name``, in index order.

    The text source order is validated once for the footprint instead of once
    per property; results and failures are the per-index operation's.
    """
    if not footprint.properties:
        return ()
    footprint_text_source_order(footprint)
    return tuple(
        _primary_property_name(footprint, p.name) for p in footprint.properties
    )


def _events(footprint):
    selected = _selected_source(footprint)
    properties = [p for p in footprint.properties if _primary_property_name(footprint, p.name) is not None]
    texts = [t for t in footprint.fp_texts if t.text_type in _LEGACY]
    if selected is None:
        if properties and texts:
            raise FootprintPrimaryFieldCapabilityError(
                "mixed primary declarations require original source order"
            )
        return [(_primary_property_name(footprint, p.name), None, p) for p in properties] + [
            (_LEGACY[t.text_type], None, t) for t in texts
        ]
    snapshot = getattr(footprint, "_primary_read_snapshot", None)
    if snapshot is None or snapshot[0] != _read_signature(footprint):
        raise ValueError("primary source snapshot is unavailable or stale")
    if hasattr(footprint, "at_x"):
        native = find_element(footprint._raw_sexp, "transform")
        source_pose = (
            FootprintTransform.from_sexp(native) if native is not None
            else FootprintTransform(*get_at(footprint._raw_sexp))
        )
        if footprint.transform != source_pose:
            raise ValueError(
                "primary source frame was mutated after source acquisition"
            )
    raw_properties = [
        item
        for item in selected
        if item[0] == "property" and _primary_property_name(footprint, unquote_string(item[1])) is not None
    ]
    raw_texts = [
        item for item in selected if item[0] == "fp_text" and item[1] in _LEGACY
    ]
    if len(properties) != len(raw_properties) or len(texts) != len(raw_texts):
        raise ValueError("primary source member history is stale")
    # Validate every recognized source leaf before any bounded interpretation
    # can refuse. A capability error must never hide malformed later evidence.
    for raw in raw_properties + raw_texts:
        if raw[0] == "property" and unquote_string(raw[1]) == "ki_description" and _primary_property_name(footprint, "ki_description") == "Description" and len(raw) != 3:
            raise ValueError("legacy ki_description accepts only its scalar value")
        _validate_primary_leaves(raw)
    for current, original in zip(properties, raw_properties, strict=True):
        if current._raw_sexp is not original and current._raw_sexp != original:
            raise ValueError("primary property order is stale")
        if current != Property.from_sexp(original):
            raise ValueError(
                "primary property facts were mutated after source acquisition"
            )
    for current, original in zip(texts, raw_texts, strict=True):
        if current._raw_sexp is not original and current._raw_sexp != original:
            raise ValueError("primary text order is stale")
        if current != FpText.from_sexp(original):
            raise ValueError("primary text facts were mutated after source acquisition")
    by_raw = {id(p._raw_sexp): p for p in properties}
    by_raw.update({id(t._raw_sexp): t for t in texts})
    return [
        (
            _primary_property_name(footprint, unquote_string(item[1])) if item[0] == "property" else _LEGACY[item[1]],
            item,
            by_raw[id(item)],
        )
        for item in selected
        if id(item) in by_raw
    ]


@public_api
def resolve_footprint_primary_values(footprint):
    """Return present exact primary slots; empty and missing remain distinct."""
    return _event_values(_events(footprint))


def _event_values(events):
    values = {}
    for name, _raw, item in events:
        values[name] = item.value if isinstance(item, Property) else item.text
    return values


@public_api
def footprint_primary_field_source(footprint, field_name):
    """Return the winning original (family, index), without parsing downstream."""
    if field_name not in _PRIMARY:
        raise ValueError("primary field selector must be Reference, Value, or Description")
    return _event_field_source(footprint, _events(footprint), field_name)


def _event_field_source(footprint, events, field_name):
    winner = None
    for name, _raw, item in events:
        if name == field_name:
            winner = item
    if winner is None:
        return None
    family = "property" if isinstance(winner, Property) else "fp_text"
    members = footprint.properties if family == "property" else footprint.fp_texts
    return family, next(index for index, item in enumerate(members) if item is winner)


@public_api
def footprint_text_source_order(footprint):
    """Original property/fp_text interleaving as existing family/index selectors."""
    selected = _selected_source(footprint)
    properties, texts = list(footprint.properties), list(footprint.fp_texts)
    if selected is None:
        if properties and texts:
            raise FootprintPrimaryFieldCapabilityError(
                "mixed text declarations require original source order"
            )
        return tuple(("property", index) for index in range(len(properties))) + tuple(
            ("fp_text", index) for index in range(len(texts))
        )
    snapshot = getattr(footprint, "_primary_read_snapshot", None)
    if snapshot is None or snapshot[0] != _read_signature(footprint):
        raise ValueError("text source snapshot is unavailable or stale")
    mapping = {}
    for family, members, decoder in [
        ("property", properties, Property),
        ("fp_text", texts, FpText),
    ]:
        raws = [item for item in selected if item[0] == family]
        if len(raws) != len(members):
            raise ValueError("text source member history is stale")
        for index, (item, raw) in enumerate(zip(members, raws, strict=True)):
            if item._raw_sexp is not raw or item != decoder.from_sexp(raw):
                raise ValueError("text source member order or facts are stale")
            mapping[id(raw)] = (family, index)
    return tuple(mapping[id(item)] for item in selected if id(item) in mapping)


def _plot_primary_fields(
    footprint, *, file_version=None, primary_errors=None, sources=None
):
    """Execution-only recovery; errors do not enter serialized plotter records.

    The source events are read and validated once for every slot. A ``sources``
    dict receives each present slot's ``footprint_primary_field_source``.
    """
    events = _events(footprint)
    values = _event_values(events)
    fields = []
    for name in _PRIMARY:
        if name not in values:
            continue
        if sources is not None:
            sources[name] = _event_field_source(footprint, events, name)
        try:
            fields.extend(
                _resolve_event_fields(
                    footprint,
                    events,
                    file_version=file_version,
                    field_name=name,
                )
            )
        except FootprintPrimaryFieldCapabilityError as error:
            if primary_errors is None:
                raise
            primary_errors.append(error)
    return values, fields


def _as_property(name, item):
    if isinstance(item, Property):
        state = copy.copy(item)
        state.name = name
        state.effects = copy.deepcopy(item.effects)
        state.render_cache = copy.deepcopy(item.render_cache)
        return state
    return Property(
        name=name,
        value=item.text,
        at_x=item.at_x,
        at_y=item.at_y,
        at_angle=item.at_angle,
        layer=item.layer,
        hide=item.hide,
        unlocked=item.unlocked,
        uuid=item.uuid,
        effects=copy.deepcopy(item.effects),
        render_cache=copy.deepcopy(item.render_cache),
        render_cache_error=item.render_cache_error,
        knockout=item.knockout,
        graphical=True,
        _raw_sexp=item._raw_sexp,
    )


def _bool_token(item):
    if isinstance(item, list):
        if len(item) == 1:
            if item[0] == "unlocked":
                raise ValueError("primary unlocked requires yes or no")
            return True
        accepted = (
            {"yes", "no"} if item[0] == "unlocked" else {"yes", "no", "true", "false"}
        )
        if (
            len(item) != 2
            or isinstance(item[1], QuotedString)
            or str(item[1]) not in accepted
        ):
            raise ValueError("primary boolean requires yes or no")
        return str(item[1]) in {"yes", "true"}
    if item == "unlocked":
        raise ValueError("primary unlocked requires yes or no")
    return True


def _primary_at(leaf):
    """The source text-position grammar has one optional legacy flag."""
    if len(leaf) < 3:
        raise ValueError("primary placement requires two finite coordinates")
    x, y = _primary_number(leaf[1]), _primary_number(leaf[2])
    tail = list(leaf[3:])
    angle = 0.0
    if tail and (tail[0] != "unlocked" or isinstance(tail[0], QuotedString)):
        angle = _primary_number(tail.pop(0))
    unlocked = tail == ["unlocked"] and not isinstance(tail[0], QuotedString)
    if tail and not unlocked:
        raise ValueError("primary placement has an invalid trailing token")
    if not all(math.isfinite(value) for value in (x, y, angle)):
        raise ValueError("primary fields require finite placement and style")
    return (x, y, angle), unlocked


def _primary_number(token):
    if isinstance(token, QuotedString):
        raise ValueError("primary numeric leaf requires an unquoted number")  # noqa: TRY004 -- malformed source syntax uses ValueError
    value = float(token)
    if not math.isfinite(value):
        raise ValueError("primary fields require finite placement and style")
    return value


def _validate_primary_leaves(raw):
    """Narrow validity pass over known leaves; optional cache facts stay raw."""
    pending = list(raw[3:])
    while pending:
        leaf = pending.pop()
        if not isinstance(leaf, list) or not leaf:
            if leaf == "unlocked":
                _bool_token(leaf)
            continue
        key = leaf[0]
        if key in {"effects", "font"}:
            if key == "font" and any(
                item == "color" for item in leaf[1:] if not isinstance(item, list)
            ):
                raise ValueError("primary font color requires four numeric components")
            pending.extend(leaf[1:])
        elif key in {"hide", "unlocked", "bold", "italic"}:
            _bool_token(leaf)
        elif key == "at":
            _primary_at(leaf)
        elif key == "layer":
            if (
                len(leaf) not in {2, 3}
                or isinstance(leaf[1], list)
                or (
                    len(leaf) == 3
                    and (leaf[2] != "knockout" or isinstance(leaf[2], QuotedString))
                )
            ):
                raise ValueError("primary layer has an invalid trailing token")
        elif key == "color":
            _validate_primary_color(leaf)
        elif key in {"size", "thickness", "line_spacing"}:
            count = 2 if key == "size" else 1
            if len(leaf) != count + 1:
                raise ValueError("primary numeric leaf has invalid arity")
            tokens = leaf[1:]
            for token in tokens:
                _primary_number(token)


def _validate_primary_color(leaf):
    """Retain legacy Monkey RGBA evidence; this is not KiCad PCB grammar."""
    if len(leaf) != 5 or any(isinstance(token, list) for token in leaf[1:]):
        raise ValueError("primary font color requires four numeric components")
    for token in leaf[1:4]:
        if isinstance(token, QuotedString) or not isinstance(token, int):
            raise ValueError("primary font color requires integer RGB channels")
        if not -(1 << 63) <= token < (1 << 63):
            raise ValueError("primary font color channel exceeds signed integer range")
    _primary_number(leaf[4])


def _require_unique_leaves(raw, start, names):
    seen = set()
    for child in raw[start:]:
        key = child[0] if isinstance(child, list) and child else child
        if key in names:
            if key in seen:
                raise FootprintPrimaryFieldCapabilityError(
                    "duplicate primary attributes are not qualified"
                )
            seen.add(key)


def _apply_effects(state, raw, incoming):
    _require_unique_leaves(raw, 1, {"font", "justify", "hide"})
    state.effects.justify = []
    size_present = False
    seen = set()
    for child in raw[1:]:
        head = child[0] if isinstance(child, list) and child else child
        if head == "font":
            if "font" in seen:
                raise FootprintPrimaryFieldCapabilityError(
                    "duplicate primary font blocks are not qualified"
                )
            seen.add("font")
            seen_leaves = set()
            for leaf in child[1:]:
                key = leaf[0] if isinstance(leaf, list) and leaf else leaf
                if key in seen_leaves:
                    raise FootprintPrimaryFieldCapabilityError(
                        "duplicate primary font leaves are not qualified"
                    )
                seen_leaves.add(key)
                if key == "size":
                    state.effects.font.size_x = incoming.effects.font.size_x
                    state.effects.font.size_y = incoming.effects.font.size_y
                    size_present = True
                elif key in {"face", "thickness", "line_spacing", "color"}:
                    setattr(
                        state.effects.font, key, getattr(incoming.effects.font, key)
                    )
                elif key in {"bold", "italic"}:
                    setattr(state.effects.font, key, _bool_token(leaf))
                else:
                    raise FootprintPrimaryFieldCapabilityError(
                        "unqualified primary font attribute"
                    )
        elif head == "justify":
            horizontal, vertical, mirrored = None, None, False
            for token in child[1:]:
                if token in {"left", "right"}:
                    horizontal = token
                elif token in {"top", "bottom"}:
                    vertical = token
                elif token == "mirror":
                    mirrored = True
                else:
                    raise FootprintPrimaryFieldCapabilityError(
                        "unqualified primary justification"
                    )
            state.effects.justify = [
                token
                for token in [horizontal, vertical, "mirror" if mirrored else None]
                if token
            ]
        elif head == "hide":
            state.hide = _bool_token(child)
        else:
            raise FootprintPrimaryFieldCapabilityError(
                "unqualified primary effect attribute"
            )
    if not size_present:
        state.effects.font.size_x = state.effects.font.size_y = 1.524
    state.effects.hide = state.hide


@public_api
def resolve_footprint_primary_fields(footprint, *, file_version=None, field_name=None):
    """Resolve qualified authored fields; per-slot selection localizes failures.

    Metadata-only properties retain values with graphical=False. Original mixed
    source order/presence is required; constructed single-family inputs are
    explicitly fully resolved records, rather than inferred partial updates.
    """
    if field_name is not None and field_name not in _PRIMARY:
        raise ValueError("primary field selector must be Reference, Value, or Description")
    return _resolve_event_fields(
        footprint, None, file_version=file_version, field_name=field_name
    )


def _resolve_event_fields(footprint, events, *, file_version, field_name):
    """``resolve_footprint_primary_fields`` over already validated ``events``."""
    snapshot = getattr(footprint, "_primary_read_snapshot", None)
    if file_version is None and snapshot is not None:
        file_version = snapshot[1]
    raw_root = getattr(footprint, "_raw_sexp", None)
    if (
        file_version is None
        and raw_root is not None
        and find_element(raw_root, "version") is not None
    ):
        file_version = int(get_value(raw_root, "version"))
    states = {}
    for name, raw, item in _events(footprint) if events is None else events:
        if field_name is not None and field_name != name:
            continue
        incoming = _as_property(name, item)
        if raw is None:
            states[name] = incoming
            continue
        scalar_alias = raw[0] == "property" and unquote_string(raw[1]) == "ki_description" and name == "Description"
        if scalar_alias:
            if len(raw) != 3:
                raise ValueError("legacy ki_description accepts only its scalar value")
            previous = states.get(name)
            if previous is not None and (previous.render_cache is not None or previous.render_cache_error):
                raise FootprintPrimaryFieldCapabilityError("inherited primary source cache has no qualified original input proof")
            state = copy.deepcopy(previous) if previous is not None else incoming
            state.name, state.value = name, incoming.value
            state._raw_sexp = raw
            if previous is None:
                state.graphical = False
            states[name] = state
            continue
        legacy = raw[0] == "fp_text"
        _require_unique_leaves(
            raw,
            3,
            {"at", "layer", "hide", "unlocked", "effects", "render_cache", "uuid"},
        )
        previous = None if legacy else states.get(name)
        state = copy.deepcopy(previous) if previous is not None else incoming
        state.name, state.value = name, incoming.value
        at, layer = find_element(raw, "at"), find_element(raw, "layer")
        has_layout = at is not None and layer is not None
        if previous is not None and previous.graphical and not has_layout:
            if at is None and (
                find_element(raw_root, "transform") is not None or any(get_at(raw_root))
            ):
                raise FootprintPrimaryFieldCapabilityError(
                    "primary partial placement requires qualified source frame replay"
                )
        elif previous is None and not has_layout:
            state.graphical = False
        if at is not None:
            state.at_x, state.at_y = incoming.at_x, incoming.at_y
        state.at_angle = incoming.at_angle if at is not None and len(at) > 3 else 0.0
        if layer is not None:
            state.layer = incoming.layer
            if incoming.knockout:
                state.knockout = True
        if has_layout:
            state.graphical = True
        state.unlocked = False
        if not legacy:
            if file_version is None and state.graphical:
                raise FootprintPrimaryFieldCapabilityError(
                    "primary property visibility needs source version context"
                )
            state.hide = file_version is not None and file_version < 20230620
        seen_effects = False
        for child in raw[3:]:
            head = child[0] if isinstance(child, list) and child else child
            if head == "hide":
                state.hide = _bool_token(child)
            elif head == "unlocked":
                state.unlocked = _bool_token(child)
            elif head == "at" and _primary_at(child)[1]:
                state.unlocked = True
            elif head == "effects":
                if seen_effects:
                    raise FootprintPrimaryFieldCapabilityError(
                        "duplicate primary effects blocks are not qualified"
                    )
                seen_effects = True
                _apply_effects(state, child, incoming)
            elif head not in {"at", "layer", "uuid", "tstamp", "render_cache"}:
                raise FootprintPrimaryFieldCapabilityError(
                    "unqualified primary field attribute"
                )
        if (
            previous is not None
            and (previous.render_cache is not None or previous.render_cache_error)
            and find_element(raw, "render_cache") is None
        ):
            raise FootprintPrimaryFieldCapabilityError(
                "inherited primary source cache has no qualified original input proof"
            )
        state.render_cache = copy.deepcopy(incoming.render_cache)
        state.render_cache_error = incoming.render_cache_error
        if incoming.uuid is not None:
            state.uuid = incoming.uuid
        state._raw_sexp = raw
        state.effects.hide = state.hide
        values = [
            state.at_x,
            state.at_y,
            state.at_angle,
            state.effects.font.size_x,
            state.effects.font.size_y,
        ]
        values.extend(
            value
            for value in [state.effects.font.thickness, state.effects.font.line_spacing]
            if value is not None
        )
        if not all(math.isfinite(value) for value in values):
            raise ValueError("primary fields require finite placement and style")
        states[name] = state
    return tuple(states[name] for name in _PRIMARY if name in states)
