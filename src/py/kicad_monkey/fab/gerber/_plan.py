"""Gerber file planning for KiCad boards on top of ``FabView``.

Maps canonical ``FabView`` layers (copper, solder mask, paste, silkscreen,
profile, keepout, KiCad user/documentation layers, pad masters, and all 17
virtual layers) to standard Gerber filenames with customizable extensions.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import TYPE_CHECKING

from msgspec import UNSET

from kicad_monkey.fab.output import FabOmitted
from kicad_monkey.fab.virtual import canonical_virtual_layer_key, virtual_layer_spec

if TYPE_CHECKING:
    from kicad_monkey.fab.view.queries import FabView
    from kicad_monkey.fab_view_contracts.generated import (
        FabGerberOptions,
        FabLayer,
    )

_FIXED_EXTENSIONS: dict[str, str] = {
    "TOP": "GTL",
    "BOTTOM": "GBL",
    "TOPOVERLAY": "GTO",
    "BOTTOMOVERLAY": "GBO",
    "TOPPASTE": "GTP",
    "BOTTOMPASTE": "GBP",
    "TOPSOLDER": "GTS",
    "BOTTOMSOLDER": "GBS",
}
_NUMBERED_EXTENSIONS = (("MECHANICAL", "GM"), ("PLANE", "GP"), ("MID", "G"))
_OUTPUT_ROLES = frozenset({"conductor", "solder_mask", "paste", "silkscreen"})
_PROFILE_EXTENSION = "GM1"
_KEEPOUT_EXTENSION = "GKO"
_KEEPOUT_KEY = "KEEPOUT"
_PROFILE_KEY = "PROFILE"
_PAD_MASTERS = (("GPT", "TOPPADMASTER"), ("GPB", "BOTTOMPADMASTER"))


def _normalize_extensions(extensions: Mapping[str, str] | None) -> dict[str, str]:
    if not extensions:
        return {}
    normalized: dict[str, str] = {}
    for raw_key, raw_value in extensions.items():
        key = raw_key.strip().lstrip(".").upper()
        if not key:
            raise ValueError(
                f"Gerber extension override key {raw_key!r} must not be empty"
            )
        canonical = canonical_virtual_layer_key(key)
        if canonical is not None:
            key = canonical
        value = raw_value.strip().lstrip(".")
        if (
            not value
            or "/" in value
            or "\\" in value
            or ":" in value
            or ".." in value
            or any(ord(ch) < 32 or ch.isspace() for ch in value)
        ):
            raise ValueError(
                f"Gerber extension override for {raw_key!r} must be a plain "
                f"extension token, got {raw_value!r}"
            )
        previous = normalized.get(key)
        if previous is not None and previous != value:
            raise ValueError(
                f"conflicting Gerber extension overrides for {key!r}: "
                f"{previous!r} vs {value!r}"
            )
        normalized[key] = value
    return normalized


def _resolve_extension(
    extensions: Mapping[str, str], layer_key: str, default_ext: str
) -> str:
    if not extensions:
        return default_ext
    by_key = extensions.get(layer_key.upper())
    by_ext = extensions.get(default_ext.upper())
    if by_key is not None and by_ext is not None and by_key.lower() != by_ext.lower():
        raise ValueError(
            f"conflicting Gerber extension overrides for {layer_key} "
            f"(.{default_ext}): {by_key!r} vs {by_ext!r}"
        )
    if by_key is not None:
        return by_key
    if by_ext is not None:
        return by_ext
    return default_ext


def _check_unique_filenames(files: Sequence[PlannedFile]) -> None:
    seen: dict[str, PlannedFile] = {}
    for file in files:
        folded = file.name.lower()
        other = seen.get(folded)
        if other is not None:
            left = other.key or other.role
            right = file.key or file.role
            raise ValueError(
                f"duplicate Gerber filename {file.name!r} for {left} and {right}"
            )
        seen[folded] = file


def gerber_extension(token: str) -> str | None:
    fixed = _FIXED_EXTENSIONS.get(token)
    if fixed is not None:
        return fixed
    for prefix, extension in _NUMBERED_EXTENSIONS:
        number = token.removeprefix(prefix)
        if number != token and number.isdigit():
            return f"{extension}{int(number)}"
    return None


@dataclass(frozen=True)
class PlannedFile:
    """One Gerber file of the board."""

    name: str
    key: str | None
    role: str
    output_strings: object | None = None
    numbered: bool = False


@dataclass(frozen=True)
class GerberFilePlan:
    """A board's planned Gerber files and any omitted layers."""

    files: tuple[PlannedFile, ...] = ()
    omitted: tuple[FabOmitted, ...] = ()

    @classmethod
    def of(
        cls,
        view: FabView,
        stem: str,
        options: FabGerberOptions | None = None,
    ) -> GerberFilePlan:
        ext_map = _normalize_extensions(
            options.extensions if options is not None else None
        )
        include_keepout = False if options is None else options.keepout
        include_profile = True if options is None else options.profile
        include_pad_masters = False if options is None else options.pad_masters
        mech_selection = UNSET if options is None else options.mechanical_layers

        rows = view.layers()
        files: list[PlannedFile] = []
        omitted: list[FabOmitted] = []

        # Standard copper, solder mask, paste, and silkscreen layers
        mid_counter = 0
        plane_counter = 0
        for row in rows:
            if row.role not in _OUTPUT_ROLES:
                continue
            if row.key.startswith("MID"):
                mid_counter += 1
                default_ext = f"G{mid_counter}"
            elif row.key.startswith("PLANE"):
                plane_counter += 1
                default_ext = f"GP{plane_counter}"
            else:
                default_ext = gerber_extension(row.key)
            if default_ext is None:
                continue
            ext = _resolve_extension(ext_map, row.key, default_ext)
            files.append(PlannedFile(f"{stem}.{ext}", row.key, row.role))

        # Mechanical / KiCad documentation & user layers
        files.extend(_mechanical_files(view, rows, stem, mech_selection, ext_map))

        if include_keepout and any(r.key == _KEEPOUT_KEY for r in rows):
            keepout_ext = _resolve_extension(ext_map, _KEEPOUT_KEY, _KEEPOUT_EXTENSION)
            files.append(PlannedFile(f"{stem}.{keepout_ext}", _KEEPOUT_KEY, "keepout"))

        if include_profile:
            profile_ext = _resolve_extension(ext_map, _PROFILE_KEY, _PROFILE_EXTENSION)
            files.append(PlannedFile(f"{stem}.{profile_ext}", None, "profile"))

        if include_pad_masters:
            for default_ext, key in _PAD_MASTERS:
                if any(r.key == key for r in rows):
                    ext = _resolve_extension(ext_map, key, default_ext)
                    files.append(PlannedFile(f"{stem}.{ext}", key, "pad_master"))

        # Virtual fab layers
        if options is not None and options.virtual_layers:
            seen_virtual: set[str] = set()
            for raw_key in options.virtual_layers:
                spec = virtual_layer_spec(raw_key)
                if spec.key in seen_virtual:
                    continue
                seen_virtual.add(spec.key)
                ext = _resolve_extension(ext_map, spec.key, spec.default_extension)
                files.append(PlannedFile(f"{stem}.{ext}", spec.key, spec.role))

        _check_unique_filenames(files)
        return cls(tuple(files), tuple(omitted))


def _mechanical_files(
    view: FabView,
    rows: Sequence[FabLayer],
    stem: str,
    selection: object,
    ext_map: Mapping[str, str],
) -> list[PlannedFile]:
    mech_rows = [r for r in rows if r.role == "mechanical"]
    if not mech_rows:
        return []
    if selection is UNSET or selection is None:
        return []
    if not isinstance(selection, (list, tuple)):
        return []
    tokens = [str(item).strip() for item in selection if str(item).strip()]
    if not tokens:
        return []
    lowered = {t.lower() for t in tokens}
    selected_rows: list[FabLayer] = []
    if "used" in lowered or "all" in lowered:
        for r in mech_rows:
            items = view.layer(r.key)
            if (
                items.lands is not UNSET
                or items.strokes is not UNSET
                or items.areas is not UNSET
            ):
                selected_rows.append(r)
    else:
        wanted = {t.upper() for t in tokens}
        for r in mech_rows:
            if r.key.upper() in wanted or r.name.upper() in wanted:
                selected_rows.append(r)

    planned: list[PlannedFile] = []
    for idx, row in enumerate(selected_rows, start=2):
        default_ext = gerber_extension(row.key) or f"GM{idx}"
        ext = _resolve_extension(ext_map, row.key, default_ext)
        planned.append(PlannedFile(f"{stem}.{ext}", row.key, "mechanical"))
    return planned


__all__ = [
    "GerberFilePlan",
    "PlannedFile",
    "gerber_extension",
]
