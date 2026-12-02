"""KiCad schematic top-level (rule_area ...) annotation.

KiCad emits this via ``SCH_IO_KICAD_SEXPR::saveRuleArea`` for
``SCH_RULE_AREA_T`` items in
``eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:1373``. The wire
format is::

    (rule_area
        [(locked yes)]
        (exclude_from_sim no)
        (in_bom yes)
        (on_board yes)
        (dnp no)
        <shape>          ; polyline | rectangle | circle | arc | bezier
    )

``SCH_RULE_AREA`` inherits ``SCH_SHAPE`` so ``saveRuleArea`` calls
``saveShape(aRuleArea)`` to emit the inner geometry. The four bools
are always written via ``KICAD_FORMAT::FormatBool`` (explicit yes/no);
``locked`` is the only one elided when false.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

from .kicad_base import unquote_string
from .kicad_sexp_preserve import SexpReader, append_unclaimed, append_custom_properties, take_custom_properties
from .kicad_sexpr import QuotedString

# Shape-type tokens dispatched by saveShape (sch_io_kicad_sexpr.cpp:1332).
_SHAPE_TOKENS = ('polyline', 'rectangle', 'circle', 'arc', 'bezier')


def _parse_bool_flag(reader: SexpReader, name: str) -> Optional[bool]:
    present, val, _ = reader.take_flag(name)
    return bool(val) if present else None


@dataclass
class SchRuleAreaVariant:
    """One ``(variant (name "...") [(dnp yes|no)] [(exclude_from_sim yes|no)] [(in_bom yes|no)])``
    override inside a rule-area instance path (KiCad v11 ``20261113``).

    ``on_board`` is immutable on rule-area variants in KiCad.
    """

    name: str = ""
    dnp: Optional[bool] = None
    exclude_from_sim: Optional[bool] = None
    in_bom: Optional[bool] = None
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchRuleAreaVariant':
        reader = SexpReader(sexp, start_index=1)
        name_val = reader.take_value('name', '')
        name = unquote_string(name_val) if name_val is not None else ''
        dnp = _parse_bool_flag(reader, 'dnp')
        exclude_from_sim = _parse_bool_flag(reader, 'exclude_from_sim')
        in_bom = _parse_bool_flag(reader, 'in_bom')
        return cls(
            name=name,
            dnp=dnp,
            exclude_from_sim=exclude_from_sim,
            in_bom=in_bom,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        res: list = ['variant', ['name', QuotedString(self.name)]]
        if self.dnp is not None:
            res.append(['dnp', 'yes' if self.dnp else 'no'])
        if self.exclude_from_sim is not None:
            res.append(['exclude_from_sim', 'yes' if self.exclude_from_sim else 'no'])
        if self.in_bom is not None:
            res.append(['in_bom', 'yes' if self.in_bom else 'no'])
        append_unclaimed(res, self._unknown_sexp)
        return res


@dataclass
class SchRuleAreaInstance:
    """One ``(project "..." (path "/..." (variant ...)))`` entry on a ``(rule_area ...)``."""

    project: str = ""
    path: str = ""
    variants: List[SchRuleAreaVariant] = field(default_factory=list)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)


def _parse_rule_area_instances(inst_sexp: list) -> List[SchRuleAreaInstance]:
    instances: List[SchRuleAreaInstance] = []
    for proj_elem in inst_sexp[1:]:
        if not (isinstance(proj_elem, list) and proj_elem and proj_elem[0] == 'project'):
            continue
        project_name = unquote_string(proj_elem[1]) if len(proj_elem) > 1 else ''
        for path_elem in proj_elem[2:]:
            if not (isinstance(path_elem, list) and path_elem and path_elem[0] == 'path'):
                continue
            path_str = unquote_string(path_elem[1]) if len(path_elem) > 1 else ''
            reader = SexpReader(path_elem, start_index=2)
            variants = [
                SchRuleAreaVariant.from_sexp(v)
                for v in reader.take_all('variant')
            ]
            instances.append(
                SchRuleAreaInstance(
                    project=project_name,
                    path=path_str,
                    variants=variants,
                    _unknown_sexp=reader.remaining(),
                )
            )
    return instances


def _instances_to_sexp(instances: List[SchRuleAreaInstance]) -> list:
    by_project: dict[str, List[SchRuleAreaInstance]] = {}
    for inst in instances:
        by_project.setdefault(inst.project, []).append(inst)
    res: list = ['instances']
    for project_name, group in by_project.items():
        proj_node: list = ['project', QuotedString(project_name)]
        for inst in group:
            path_node: list = ['path', QuotedString(inst.path)]
            for variant in inst.variants:
                path_node.append(variant.to_sexp())
            append_unclaimed(path_node, inst._unknown_sexp)
            proj_node.append(path_node)
        res.append(proj_node)
    return res


@dataclass
class SchRuleArea:
    """Top-level schematic rule-area annotation."""

    locked: bool = False
    exclude_from_sim: bool = False
    in_bom: bool = True
    on_board: bool = True
    dnp: bool = False
    shape: Optional[object] = None
    instances: List[SchRuleAreaInstance] = field(default_factory=list, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    def resolve_flags(
        self,
        variant_name: Optional[str],
        *,
        sheet_path: Optional[str] = None,
        project_name: Optional[str] = None,
    ) -> Tuple[bool, bool, bool, bool]:
        """Return effective ``(dnp, exclude_from_sim, in_bom, on_board)`` for *variant_name*.

        ``on_board`` is immutable across rule-area variants per KiCad v11 (`20261113`).
        """
        dnp = bool(self.dnp)
        exclude_from_sim = bool(self.exclude_from_sim)
        in_bom = bool(self.in_bom)
        on_board = bool(self.on_board)
        if not variant_name or not self.instances:
            return (dnp, exclude_from_sim, in_bom, on_board)

        norm_target = sheet_path.rstrip('/') if sheet_path else None
        selected: Optional[SchRuleAreaInstance] = None
        if norm_target is not None:
            matches = [
                inst for inst in self.instances
                if inst.path.rstrip('/') == norm_target
            ]
            if project_name:
                proj_matches = [inst for inst in matches if inst.project == project_name]
                if proj_matches:
                    matches = proj_matches
            if matches:
                selected = matches[0]
        elif self.instances:
            selected = self.instances[0]

        if selected is None:
            return (dnp, exclude_from_sim, in_bom, on_board)

        for variant in selected.variants:
            if variant.name == variant_name:
                if variant.dnp is not None:
                    dnp = bool(variant.dnp)
                if variant.exclude_from_sim is not None:
                    exclude_from_sim = bool(variant.exclude_from_sim)
                if variant.in_bom is not None:
                    in_bom = bool(variant.in_bom)
                break
        return (dnp, exclude_from_sim, in_bom, on_board)

    def polygon_points(self) -> List[Tuple[float, float]]:
        """Extract the rule area's closed 2D outline polygon in schematic mm coordinates."""
        shape = self.shape
        if shape is None:
            return []
        raw_pts = getattr(shape, 'points', None)
        if not isinstance(raw_pts, list):
            raw_pts = getattr(shape, 'pts', None)
        if isinstance(raw_pts, list):
            pts = []
            for pt in raw_pts:
                if hasattr(pt, 'x') and hasattr(pt, 'y'):
                    pts.append((float(pt.x), float(pt.y)))
                elif isinstance(pt, (list, tuple)) and len(pt) >= 2:
                    pts.append((float(pt[0]), float(pt[1])))
            return pts
        if hasattr(shape, 'start_x') and hasattr(shape, 'end_x'):
            x1 = float(getattr(shape, 'start_x'))
            y1 = float(getattr(shape, 'start_y'))
            x2 = float(getattr(shape, 'end_x'))
            y2 = float(getattr(shape, 'end_y'))
            return [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
        if hasattr(shape, 'center_x') and hasattr(shape, 'radius'):
            cx = float(getattr(shape, 'center_x'))
            cy = float(getattr(shape, 'center_y'))
            r = abs(float(getattr(shape, 'radius')))
            return [
                (cx + r * math.cos(2.0 * math.pi * i / 32.0), cy + r * math.sin(2.0 * math.pi * i / 32.0))
                for i in range(32)
            ]
        if isinstance(shape, list) and shape:
            tag = str(shape[0])
            if tag == 'polyline':
                for elem in shape[1:]:
                    if isinstance(elem, list) and elem and elem[0] == 'pts':
                        return [
                            (float(xy[1]), float(xy[2]))
                            for xy in elem[1:]
                            if isinstance(xy, list) and len(xy) >= 3 and xy[0] == 'xy'
                        ]
            elif tag == 'rectangle':
                sx = sy = ex = ey = None
                for elem in shape[1:]:
                    if isinstance(elem, list) and len(elem) >= 3:
                        if elem[0] == 'start':
                            sx, sy = float(elem[1]), float(elem[2])
                        elif elem[0] == 'end':
                            ex, ey = float(elem[1]), float(elem[2])
                if sx is not None and sy is not None and ex is not None and ey is not None:
                    return [(sx, sy), (ex, sy), (ex, ey), (sx, ey)]
            elif tag == 'circle':
                cx = cy = r = None
                for elem in shape[1:]:
                    if isinstance(elem, list):
                        if len(elem) >= 3 and elem[0] == 'center':
                            cx, cy = float(elem[1]), float(elem[2])
                        elif len(elem) >= 2 and elem[0] == 'radius':
                            r = abs(float(elem[1]))
                if cx is not None and cy is not None and r is not None:
                    return [
                        (cx + r * math.cos(2.0 * math.pi * i / 32.0), cy + r * math.sin(2.0 * math.pi * i / 32.0))
                        for i in range(32)
                    ]
        return []

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchRuleArea':
        from .kicad_sch_shapes import SchPolyline, SchRectangle

        reader = SexpReader(sexp, start_index=1)

        def _bool(name: str, default: bool) -> bool:
            present, val, _ = reader.take_flag(name)
            return bool(val) if present else default

        locked = _bool('locked', False)
        exclude_from_sim = _bool('exclude_from_sim', False)
        in_bom = _bool('in_bom', True)
        on_board = _bool('on_board', True)
        dnp = _bool('dnp', False)

        instances: List[SchRuleAreaInstance] = []
        for inst_elem in reader.take_all('instances'):
            instances.extend(_parse_rule_area_instances(inst_elem))

        shape: Optional[object] = None
        for tag in _SHAPE_TOKENS:
            elem = reader.take(tag)
            if elem is not None:
                if tag == 'polyline':
                    shape = SchPolyline.from_sexp(elem)
                elif tag == 'rectangle':
                    shape = SchRectangle.from_sexp(elem)
                else:
                    shape = elem
                break

        return cls(
            locked=locked,
            exclude_from_sim=exclude_from_sim,
            in_bom=in_bom,
            on_board=on_board,
            dnp=dnp,
            shape=shape,
            instances=instances,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ['rule_area']
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['exclude_from_sim', 'yes' if self.exclude_from_sim else 'no'])
        result.append(['in_bom', 'yes' if self.in_bom else 'no'])
        result.append(['on_board', 'yes' if self.on_board else 'no'])
        result.append(['dnp', 'yes' if self.dnp else 'no'])
        if self.instances:
            result.append(_instances_to_sexp(self.instances))
        if self.shape is not None:
            if isinstance(self.shape, list):
                result.append(self.shape)
            else:
                to_sexp = getattr(self.shape, "to_sexp", None)
                if callable(to_sexp):
                    result.append(to_sexp())
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


__all__ = ['SchRuleArea', 'SchRuleAreaInstance', 'SchRuleAreaVariant']
