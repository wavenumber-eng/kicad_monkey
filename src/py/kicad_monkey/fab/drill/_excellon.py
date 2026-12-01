"""Excellon NC drill text in the form Altium writes it.

Metric with leading zeros kept and trailing zeros left out (``METRIC,LZ``,
``;FILE_FORMAT=4:4`` by default). A file holds hits (drilled holes) or routs
(``G00`` to the start, ``M15`` down, ``G01`` moves, ``M16`` up), as Altium's
NC drill files do.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass, field
from typing import Literal

from kicad_monkey.fab.geometry.placed import PlacedPoint

Plating = Literal["PLATED", "NON_PLATED"]


@dataclass(frozen=True, slots=True)
class ExcellonFormat:
    """Integer and decimal digits of a millimetre; 4:4 is a 100 nm grid."""

    integer_digits: int = 4
    decimal_digits: int = 4

    @property
    def ticks_per_nm(self) -> float:
        return 10.0**self.decimal_digits / 1e6


@dataclass(frozen=True, slots=True)
class ExcellonHit:
    tool: int
    point: PlacedPoint


@dataclass(frozen=True, slots=True)
class ExcellonRout:
    """A tool path: plunge at the first point, then move through the rest."""

    tool: int
    points: tuple[PlacedPoint, ...]


@dataclass(frozen=True)
class ExcellonFile:
    """One NC drill file: its tools (number, diameter in nm), then its work."""

    format: ExcellonFormat
    tools: tuple[tuple[int, float], ...]
    plating: Plating | None = None
    hits: tuple[ExcellonHit, ...] = ()
    routs: tuple[ExcellonRout, ...] = field(default=())


def _number(value_nm: float, notation: ExcellonFormat) -> str:
    """Explicit decimal millimetre coordinate (unambiguous across all Excellon viewers & fab CAM)."""
    mm = value_nm / 1e6
    text = f"{mm:.{notation.decimal_digits}f}"
    # Avoid negative zero (-0.0000)
    if float(text) == 0.0:
        return f"{0.0:.{notation.decimal_digits}f}"
    return text


def _xy(point: PlacedPoint, notation: ExcellonFormat) -> str:
    return f"X{_number(point[0], notation)}Y{_number(point[1], notation)}"


def _header(file: ExcellonFile) -> list[str]:
    notation = file.format
    lines = [
        "M48",
        ";DRILL file {kicad-monkey} date",
        "FMAT,2",
        "METRIC",
    ]
    if file.plating is not None:
        lines.append(f";TYPE={file.plating}")
    for number, diameter in file.tools:
        size = diameter / 1e6
        lines.append(f"T{number:02d}C{size:.{notation.decimal_digits}f}")
    lines.append("%")
    lines.append("G90")
    lines.append("G05")
    return lines


def _hits(hits: Sequence[ExcellonHit], notation: ExcellonFormat) -> list[str]:
    lines: list[str] = []
    tool = None
    for hit in hits:
        if hit.tool != tool:
            tool = hit.tool
            lines.append(f"T{tool:02d}")
        lines.append(_xy(hit.point, notation))
    return lines


def _routs(routs: Sequence[ExcellonRout], notation: ExcellonFormat) -> list[str]:
    lines: list[str] = []
    tool = None
    for rout in routs:
        if rout.tool != tool:
            tool = rout.tool
            lines.append(f"T{tool:02d}")
        if len(rout.points) == 2:
            # Standard 2-point Excellon G85 slot
            lines.append(
                f"{_xy(rout.points[0], notation)}G85{_xy(rout.points[1], notation)}"
            )
        else:
            lines.append(f"G00{_xy(rout.points[0], notation)}")
            lines.append("M15")
            lines.extend(f"G01{_xy(point, notation)}" for point in rout.points[1:])
            lines.append("M16")
    return lines


def serialize(file: ExcellonFile) -> str:
    """The file as Excellon text."""

    lines = _header(file)
    if file.hits:
        lines.extend(_hits(file.hits, file.format))
    if file.routs:
        lines.extend(_routs(file.routs, file.format))
    lines.append("M30")
    return "\n".join(lines) + "\n"
