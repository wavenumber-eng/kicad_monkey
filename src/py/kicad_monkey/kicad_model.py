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

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Model':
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
