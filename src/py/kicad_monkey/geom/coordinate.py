"""Canonical generated 2D coordinate carrier and unit constants."""

from kicad_monkey.geom.generated import Coordinate2D

NM_PER_MM = 1_000_000
NM_PER_MIL = 25_400
NM_PER_INCH = 25_400_000

__all__ = ("NM_PER_INCH", "NM_PER_MIL", "NM_PER_MM", "Coordinate2D")
