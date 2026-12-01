"""Canonical shared analytic geometry contracts."""

# pyright: reportUnsupportedDunderAll=false

from .bounds import geometry_bounds
from .generated import *  # noqa: F403
from .generated import __all__ as _generated_all

__all__ = (*_generated_all, "geometry_bounds")  # noqa: PLE0604
