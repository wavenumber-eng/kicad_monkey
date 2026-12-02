"""
KiCad 3D Model and Embedded File Elements

One class per file.
Note: Model and EmbeddedFile are kept together as they're closely related.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
import math
from typing import Any, List, Literal, Optional, Tuple

from .kicad_sexpr import QuotedString, FormattedDataBlock
from .kicad_sexp_preserve import SexpReader, append_unclaimed
from .kicad_base import (
    find_element,
    unquote_string,
)


@dataclass
class Model:
    """3D model reference."""
    path: str
    offset: Tuple[float, float, float] = (0.0, 0.0, 0.0)
    scale: Tuple[float, float, float] = (1.0, 1.0, 1.0)
    rotate: Tuple[float, float, float] = (0.0, 0.0, 0.0)
    _raw_sexp: Optional[list] = field(default=None, repr=False)
    hidden: bool | None = None
    opacity: float | None = None
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @staticmethod
    def is_extruded_sexp(sexp: list) -> bool:
        """Return True if a ``(model ...)`` S-expression is a KiCad v11 extruded 3D body."""
        if not isinstance(sexp, list) or len(sexp) < 2 or sexp[0] != 'model':
            return False
        if isinstance(sexp[1], list) and len(sexp[1]) >= 2 and sexp[1][0] == 'type' and sexp[1][1] == 'extruded':
            return True
        if isinstance(sexp[1], list):
            for child in sexp[1:]:
                if isinstance(child, list) and len(child) >= 2 and child[0] == 'type' and child[1] == 'extruded':
                    return True
        return False

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Model':
        if cls.is_extruded_sexp(sexp):
            raise ValueError("Extruded 3D body requires ExtrudedModel.from_sexp()")
        path = unquote_string(sexp[1])
        reader = SexpReader(sexp, start_index=2)

        offset_elem = reader.take_last('offset')
        legacy_offset = reader.take_last('at')
        if offset_elem is not None and legacy_offset is not None:
            raise ValueError("Mixed legacy and modern model offset declarations")
        offset_elem = offset_elem if offset_elem is not None else legacy_offset
        offset = (0.0, 0.0, 0.0)
        if offset_elem:
            xyz = find_element(offset_elem, 'xyz')
            if xyz:
                offset = (float(xyz[1]), float(xyz[2]), float(xyz[3]))
                if legacy_offset is not None:
                    offset = tuple(value * 25.4 for value in offset)

        scale_elem = reader.take_last('scale')
        scale = (1.0, 1.0, 1.0)
        if scale_elem:
            xyz = find_element(scale_elem, 'xyz')
            if xyz:
                scale = (float(xyz[1]), float(xyz[2]), float(xyz[3]))

        rotate_elem = reader.take_last('rotate')
        rotate = (0.0, 0.0, 0.0)
        if rotate_elem:
            xyz = find_element(rotate_elem, 'xyz')
            if xyz:
                rotate = (float(xyz[1]), float(xyz[2]), float(xyz[3]))

        hide_rows = reader.take_all('hide')
        bare_hide = reader.take_bare_atom('hide')
        if len(hide_rows) > 1 or bare_hide and hide_rows:
            raise ValueError("Ambiguous duplicate model hide declarations")
        hidden = True if bare_hide else None
        if hide_rows:
            row = hide_rows[0]
            token = row[1] if len(row) > 1 else 'yes'
            if token not in {'yes', 'no'}:
                raise ValueError("Expected yes/no for model hide")
            hidden = token == 'yes'
        opacity = reader.take_value('opacity', None)
        opacity = None if opacity is None else float(opacity)
        if any(not math.isfinite(value) for value in (*offset, *scale, *rotate)) or opacity is not None and not math.isfinite(opacity):
            raise ValueError("Expected finite model transform and opacity")
        return cls(
            path=path,
            offset=offset,
            scale=scale,
            rotate=rotate,
            _raw_sexp=sexp,
            hidden=hidden,
            opacity=opacity,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result = ['model', QuotedString(self.path)]
        result.append(['offset', ['xyz', self.offset[0], self.offset[1], self.offset[2]]])
        result.append(['scale', ['xyz', self.scale[0], self.scale[1], self.scale[2]]])
        result.append(['rotate', ['xyz', self.rotate[0], self.rotate[1], self.rotate[2]]])
        if self.hidden is not None:
            result.append(['hide', 'yes' if self.hidden else 'no'])
        if self.opacity is not None:
            result.append(['opacity', self.opacity])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class ExtrudedModel:
    """KiCad v11 (20260410 / 20260930) procedural extruded 3D body: ``(model (type extruded) ...)``."""

    overall_height: float = 0.0
    body_pcb_gap: float = 0.0
    layer: str = "auto"  # "auto" | "pad_bbox" | KiCad layer name (e.g. "F.Fab", "F.CrtYd")
    material: str = "plastic"  # "plastic" | "matte" | "metal" | "copper"
    color: Optional[Tuple[float, float, float, float]] = None  # None -> unspecified
    offset: Tuple[float, float, float] = (0.0, 0.0, 0.0)
    scale: Tuple[float, float, float] = (1.0, 1.0, 1.0)
    rotate: Tuple[float, float, float] = (0.0, 0.0, 0.0)
    hidden: Optional[bool] = None
    uuid: Optional[str] = None
    _raw_sexp: Optional[list] = field(default=None, repr=False)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'ExtrudedModel':
        if not Model.is_extruded_sexp(sexp):
            raise ValueError("Expected '(model (type extruded) ...)'")
        reader = SexpReader(sexp, start_index=1)
        reader.take_all('type')

        uuid_val = reader.take_value('uuid', None)
        uuid_str = None if uuid_val is None else unquote_string(uuid_val)

        hide_rows = reader.take_all('hide')
        bare_hide = reader.take_bare_atom('hide')
        if len(hide_rows) > 1 or (bare_hide and hide_rows):
            raise ValueError("Ambiguous duplicate extruded model hide declarations")
        hidden: Optional[bool] = True if bare_hide else None
        if hide_rows:
            row = hide_rows[0]
            token = row[1] if len(row) > 1 else 'yes'
            if token not in {'yes', 'no'}:
                raise ValueError("Expected yes/no for extruded model hide")
            hidden = token == 'yes'

        oh_val = reader.take_value('overall_height', None)
        overall_height = 0.0 if oh_val is None else float(oh_val)
        gap_val = reader.take_value('body_pcb_gap', None)
        body_pcb_gap = 0.0 if gap_val is None else float(gap_val)

        layer_val = reader.take_value('layer', None)
        layer = 'auto' if layer_val is None else unquote_string(layer_val)

        mat_val = reader.take_value('material', None)
        material = 'plastic' if mat_val is None else unquote_string(mat_val)

        color: Optional[Tuple[float, float, float, float]] = None
        color_elem = reader.take_last('color')
        if color_elem is not None and len(color_elem) >= 2:
            if len(color_elem) == 2 and unquote_string(color_elem[1]) == 'unspecified':
                color = None
            elif len(color_elem) >= 5:
                color = (
                    float(color_elem[1]),
                    float(color_elem[2]),
                    float(color_elem[3]),
                    float(color_elem[4]),
                )

        def _parse_xyz(tag: str, default: Tuple[float, float, float]) -> Tuple[float, float, float]:
            elem = reader.take_last(tag)
            if elem is None:
                return default
            xyz = find_element(elem, 'xyz')
            if xyz and len(xyz) >= 4:
                return (float(xyz[1]), float(xyz[2]), float(xyz[3]))
            return default

        offset = _parse_xyz('offset', (0.0, 0.0, 0.0))
        scale = _parse_xyz('scale', (1.0, 1.0, 1.0))
        rotate = _parse_xyz('rotate', (0.0, 0.0, 0.0))

        nums = (overall_height, body_pcb_gap, *offset, *scale, *rotate, *(color or ()))
        if any(not math.isfinite(v) for v in nums):
            raise ValueError("Expected finite numeric values in extruded 3D model")

        return cls(
            overall_height=overall_height,
            body_pcb_gap=body_pcb_gap,
            layer=layer,
            material=material,
            color=color,
            offset=offset,
            scale=scale,
            rotate=rotate,
            hidden=hidden,
            uuid=uuid_str,
            _raw_sexp=sexp,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result: list = ['model', ['type', 'extruded']]
        if self.uuid is not None:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.hidden is not None:
            result.append(['hide', 'yes' if self.hidden else 'no'])
        result.append(['overall_height', self.overall_height])
        result.append(['body_pcb_gap', self.body_pcb_gap])
        if self.layer in ('auto', 'pad_bbox'):
            result.append(['layer', self.layer])
        else:
            result.append(['layer', QuotedString(self.layer)])
        result.append(['material', self.material])
        if self.color is None:
            result.append(['color', 'unspecified'])
        else:
            result.append(['color', self.color[0], self.color[1], self.color[2], self.color[3]])
        result.append(['offset', ['xyz', self.offset[0], self.offset[1], self.offset[2]]])
        result.append(['scale', ['xyz', self.scale[0], self.scale[1], self.scale[2]]])
        result.append(['rotate', ['xyz', self.rotate[0], self.rotate[1], self.rotate[2]]])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class EmbeddedFile:
    """Embedded file (font, model, etc.)."""
    name: str
    file_type: str
    data: str  # Base64 encoded data
    checksum: str = ""
    data_presence: Literal['absent', 'empty', 'encoded'] | None = None
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    def __post_init__(self):
        if self.data_presence is None:
            self.data_presence = 'encoded' if self.data.strip() else 'empty'

    @classmethod
    def from_bytes(cls, name: str, file_type: str, payload: bytes) -> 'EmbeddedFile':
        """Pack actual file bytes as bounded KiCad zstd/base64 with SHA-256."""
        from .kicad_embedded_resources import _encode_embedded_file

        return _encode_embedded_file(cls, name, file_type, payload)

    @classmethod
    def from_kicad_bytes(cls, name: str, file_type: str, payload: bytes) -> 'EmbeddedFile':
        """Pack file bytes in KiCad 10.0.8 native format (zstd L15 + content size + MMH3-128)."""
        from .kicad_embedded_resources import _encode_embedded_file

        return _encode_embedded_file(cls, name, file_type, payload, kicad_native=True)

    @classmethod
    def from_worksheet(cls, path: Path | str) -> 'EmbeddedFile':
        """Pack a ``.wks`` drawing sheet into a KiCad embedded-file payload.

        Uses the same scheme KiCad reads: zstd-compressed, base64-encoded data
        with a SHA-256 checksum of the raw bytes. The KiCad format primitive
        lives here so higher layers never re-implement compression/hashing.
        """
        wks_path = Path(path)
        payload = wks_path.read_bytes()
        return cls.from_bytes(wks_path.name, "worksheet", payload)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'EmbeddedFile':
        reader = SexpReader(sexp)
        name = unquote_string(reader.take_value('name', ''))
        file_type = reader.take_value('type', 'other')

        # Parse data - may be pipe-delimited or quoted strings
        data_elem = reader.take_last('data')
        data_parts = []
        if data_elem:
            for item in data_elem[1:]:
                if isinstance(item, (str, QuotedString)):
                    # Remove pipe delimiters
                    s = str(item).strip('|')
                    data_parts.append(s)
        data = ''.join(data_parts)

        checksum = unquote_string(reader.take_value('checksum', ''))

        return cls(
            name=name,
            file_type=file_type,
            data=data,
            checksum=checksum,
            data_presence='absent' if data_elem is None else 'encoded' if data.strip() else 'empty',
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result = ['file',
                  ['name', QuotedString(self.name)],
                  ['type', self.file_type]]

        if self.data_presence != 'absent':
            data_block = FormattedDataBlock(self.data)
            result.append(['data', data_block])

        if self.checksum:
            result.append(['checksum', QuotedString(self.checksum)])

        append_unclaimed(result, self._unknown_sexp)
        return result
