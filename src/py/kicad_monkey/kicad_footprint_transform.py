"""Native KiCad board footprint placement transforms."""

from __future__ import annotations

import math
from dataclasses import dataclass

from ._api_markers import public_api

FIRST_FOOTPRINT_TRANSFORM_VERSION = 20260616


@public_api
@dataclass(frozen=True)
class FootprintTransform:
    """Footprint-frame to board-frame placement in millimetres and degrees.

    KiCad scales along local axes, rotates counterclockwise on screen, then
    translates. The footprint's layer and already mirrored children describe
    board side independently of this transform.
    """

    x_mm: float = 0.0
    y_mm: float = 0.0
    rotation_deg: float = 0.0
    scale_x: float = 1.0
    scale_y: float = 1.0

    def __post_init__(self) -> None:
        if not all(
            math.isfinite(value)
            for value in (
                self.x_mm,
                self.y_mm,
                self.rotation_deg,
                self.scale_x,
                self.scale_y,
            )
        ):
            raise ValueError("Footprint transform values must be finite")
        if self.scale_x <= 0 or self.scale_y <= 0:
            raise ValueError("Footprint transform scales must be positive")

    @classmethod
    def from_sexp(cls, node: list) -> FootprintTransform:
        """Read a native KiCad ``transform`` node."""
        if not node or node[0] != "transform":
            raise ValueError("Expected a footprint transform")
        parts: dict[str, tuple[float, ...]] = {}
        arity = {"translate": 2, "rotate": 1, "scale": 2}
        for part in node[1:]:
            if not isinstance(part, list) or not part or not isinstance(part[0], str):
                raise ValueError("Malformed footprint transform component")
            key = part[0]
            if key not in arity or key in parts or len(part) != 1 + arity[key]:
                raise ValueError(f"Invalid footprint transform component {key!r}")
            if not all(isinstance(value, (int, float)) for value in part[1:]):
                raise ValueError(
                    f"Footprint transform component {key!r} requires numbers"
                )
            parts[key] = tuple(float(value) for value in part[1:])
        x_mm, y_mm = parts.get("translate", (0.0, 0.0))
        (rotation_deg,) = parts.get("rotate", (0.0,))
        scale_x, scale_y = parts.get("scale", (1.0, 1.0))
        return cls(x_mm, y_mm, rotation_deg, scale_x, scale_y)

    def to_sexp(self) -> list:
        """Write the native KiCad ``transform`` node."""
        return [
            "transform",
            ["translate", self.x_mm, self.y_mm],
            ["rotate", self.rotation_deg],
            ["scale", self.scale_x, self.scale_y],
        ]

    def map_vector(self, x_mm: float, y_mm: float) -> tuple[float, float]:
        """Apply scale and rotation to a footprint-local vector, with Y down."""
        angle = math.radians(self.rotation_deg)
        c = math.cos(angle)
        s = math.sin(angle)
        x = x_mm * self.scale_x
        y = y_mm * self.scale_y
        return x * c + y * s, -x * s + y * c

    def map_point(self, x_mm: float, y_mm: float) -> tuple[float, float]:
        """Map a footprint-local point to board millimetres, with Y down."""
        x, y = self.map_vector(x_mm, y_mm)
        return x + self.x_mm, y + self.y_mm

    def unmap_point(self, x_mm: float, y_mm: float) -> tuple[float, float]:
        """Map board millimetres back to the footprint-local frame, with Y down."""
        x = x_mm - self.x_mm
        y = y_mm - self.y_mm
        angle = math.radians(self.rotation_deg)
        c, s = math.cos(angle), math.sin(angle)
        return (x * c - y * s) / self.scale_x, (x * s + y * c) / self.scale_y

    @property
    def is_unit_scale(self) -> bool:
        """Return True when scale is effectively ``(1.0, 1.0)``."""
        return abs(self.scale_x - 1.0) <= 1e-9 and abs(self.scale_y - 1.0) <= 1e-9

    @property
    def is_uniform_scale(self) -> bool:
        """Return True when ``scale_x`` and ``scale_y`` agree within KiCad tolerance."""
        return abs(self.scale_x - self.scale_y) <= 1e-9 * max(
            abs(self.scale_x), abs(self.scale_y), 1.0
        )

    @property
    def linear_scale(self) -> float:
        """KiCad linear scale factor: ``scale_x`` if uniform, else ``(sx + sy) / 2``."""
        return self.scale_x if self.is_uniform_scale else 0.5 * (self.scale_x + self.scale_y)

    def conjugate_pad_scale(self, rel_orient_deg: float) -> tuple[float, float]:
        """Conjugate footprint scale into a pad's local frame (KiCad ``scaleInChildFrame``)."""
        sx = abs(self.scale_x)
        sy = abs(self.scale_y)
        if self.is_uniform_scale:
            return sx, sy
        rad = math.radians(rel_orient_deg)
        c = math.cos(rad)
        s = math.sin(rad)
        c2, s2 = c * c, s * s
        return sx * c2 + sy * s2, sx * s2 + sy * c2
