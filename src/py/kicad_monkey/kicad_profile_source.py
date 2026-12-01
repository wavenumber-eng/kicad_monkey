"""Validated original acquisition text for the owning board-profile consumer."""

from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass

from ._api_markers import public_api
from .kicad_base import get_value, unquote_string

_BOARD = {"gr_line", "gr_arc", "gr_rect", "gr_circle", "gr_poly", "gr_curve"}
_LOCAL = {"fp_line", "fp_arc", "fp_rect", "fp_circle", "fp_poly", "fp_curve"}


class ProfileSourceAcquisitionRequiredError(ValueError):
    """A constructed board has no original acquisition to replay."""


@dataclass(frozen=True)
class _ProfileAcquisition:
    text: str
    root: list
    proof: str


def _typed_token(value):
    if isinstance(value, list):
        return [_typed_token(child) for child in value]
    if isinstance(value, float):
        return [type(value).__name__, value.hex()]
    return [type(value).__name__, value]


def _edge(row):
    return (
        isinstance(row, list)
        and row
        and unquote_string(get_value(row, "layer", "")) == "Edge.Cuts"
    )


def _owner_rows(owner, raw, families):
    rows = [
        row
        for row in raw[1:]
        if isinstance(row, list) and row and row[0] in families and _edge(row)
    ]
    actual = []
    seen = set()
    for family in sorted(families):
        collection = getattr(owner, family + "s", ())
        for item in collection:
            if getattr(item, "layer", None) != "Edge.Cuts":
                continue
            acquired = getattr(item, "_raw_sexp", None)
            if acquired is None or sum(row is acquired for row in rows) != 1:
                raise ValueError(
                    "profile Source member lacks exact acquisition membership"
                )
            original = type(item).from_sexp(acquired)
            if item.to_sexp() != original.to_sexp():
                raise ValueError("profile Source member changed after acquisition")
            ordinal = next(index for index, row in enumerate(rows) if row is acquired)
            if ordinal in seen:
                raise ValueError("profile Source has duplicate typed member ownership")
            seen.add(ordinal)
            actual.append((family, ordinal, _typed_token(item.to_sexp())))
    # Some acquired Source families lack a Python DTO. Their exact raw rows
    # remain in the proof; the profile transform decides capability admission.
    return [_typed_token(rows), actual]


def _proof(board):
    raw = getattr(board, "_raw_sexp", None)
    if not isinstance(raw, list) or not raw or raw[0] != "kicad_pcb":
        raise ValueError("profile Source requires an acquired board root")
    raw_footprints = [
        row
        for row in raw[1:]
        if isinstance(row, list) and row and row[0] in {"footprint", "module"}
    ]
    footprints = list(board.footprints)
    result = [
        _typed_token(
            [
                row
                for row in raw[1:]
                if isinstance(row, list) and row and row[0] == "version"
            ]
        ),
        board.version,
        _owner_rows(board, raw, _BOARD),
    ]
    for index, row in enumerate(raw_footprints):
        has_outline = any(
            child[0] in _LOCAL and _edge(child)
            for child in row[1:]
            if isinstance(child, list) and child
        )
        if not has_outline:
            continue
        if (
            index >= len(footprints)
            or getattr(footprints[index], "_raw_sexp", None) is not row
        ):
            raise ValueError("profile Source footprint owner membership changed")
        fp = footprints[index]
        pose = [
            getattr(fp, name, None) for name in ("layer", "at_x", "at_y", "at_angle")
        ]
        result.append(
            [
                index,
                _typed_token(
                    [
                        child
                        for child in row[1:]
                        if isinstance(child, list)
                        and child
                        and child[0] in {"layer", "at"}
                    ]
                ),
                pose,
                _owner_rows(fp, row, _LOCAL),
            ]
        )
    # Added typed local outlines cannot hide behind original raw membership.
    for index, fp in enumerate(footprints):
        if fp.outline_items() and (
            index >= len(raw_footprints)
            or getattr(fp, "_raw_sexp", None) is not raw_footprints[index]
        ):
            raise ValueError("profile Source has a detached outline owner")
        if fp.outline_items():
            _owner_rows(fp, raw_footprints[index], _LOCAL)
    return hashlib.sha256(
        json.dumps(
            result, ensure_ascii=False, allow_nan=False, separators=(",", ":")
        ).encode()
    ).hexdigest()


def _capture_board_profile_source(board, text):
    board._profile_acquisition = _ProfileAcquisition(
        text, board._raw_sexp, _proof(board)
    )


@public_api
def board_profile_source_text(board):
    """Return original text only while actual acquired profile inputs are current.

    Unrelated net/text/project edits do not affect this selected Source operation.
    Constructed boards and edited profile members cannot replay a stale source.
    """
    snapshot = getattr(board, "_profile_acquisition", None)
    if not isinstance(snapshot, _ProfileAcquisition):
        raise ProfileSourceAcquisitionRequiredError(
            "board profile source text requires original acquisition"
        )
    if board._raw_sexp is not snapshot.root or _proof(board) != snapshot.proof:
        raise ValueError("board profile Source prerequisites changed after acquisition")
    return snapshot.text
