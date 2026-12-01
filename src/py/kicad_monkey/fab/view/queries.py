"""Normalized FabView query interface and JSON dump reader for KiCad Monkey.

Every downstream consumer — virtual layers, SVG, Gerber X2/X1, NC drill,
IPC-2581B, and Micro-STEP — reads only ``FabView`` answers expressed in the
generated TypeSpec/msgspec contracts (whole nanometres, ``+Y`` up).
"""

from __future__ import annotations

from collections.abc import Mapping
from os import PathLike
from pathlib import Path
from typing import TYPE_CHECKING, TypeVar, cast

from msgspec import UNSET, UnsetType

from kicad_monkey._generated_codecs import cached_structural_codec
from kicad_monkey.fab_view_contracts.generated import (
    FabAppearance,
    FabBoard,
    FabBoardRegion,
    FabBody,
    FabBomLine,
    FabComponent,
    FabCounterhole,
    FabDiagnostic,
    FabDrillPair,
    FabFontReport,
    FabHole,
    FabLayer,
    FabLayerItems,
    FabModel,
    FabNet,
    FabOwner,
    FabPackage,
    FabPadstack,
    FabProfile,
    FabRepeat,
    FabStackup,
    FabStepData,
    FabViewA0,
    FabViewContext,
    GeneratedStructuralCodec,
)

if TYPE_CHECKING:
    from kicad_monkey.fab.virtual._types import VirtualLayerOptions, VirtualLayerResult

PROFILE_KEY = "PROFILE"
CHILD_MISSING = "embedded_board_child_missing"

_T = TypeVar("_T")


def _listed(items: tuple[_T, ...] | list[_T] | UnsetType | None) -> tuple[_T, ...]:
    if items is None or isinstance(items, UnsetType):
        return ()
    return tuple(items)


class FabView:
    """Base interface for a normalized, read-only fabrication view of a PCB or footprint."""

    def context(self) -> FabViewContext:
        raise NotImplementedError

    def board(self) -> FabBoard:
        raise NotImplementedError

    def layers(self) -> tuple[FabLayer, ...]:
        raise NotImplementedError

    def layer(self, key: str) -> FabLayerItems:
        raise NotImplementedError

    def layer_all_films(self, key: str) -> FabLayerItems:
        """Mask or paste layer items across all films (default: same as ``layer``)."""
        return self.layer(key)

    def holes(self) -> tuple[FabHole, ...]:
        return ()

    def counterholes(self) -> tuple[FabCounterhole, ...]:
        return ()

    def drill_pairs(self) -> tuple[FabDrillPair, ...]:
        return ()

    def profile(self) -> FabProfile | None:
        return None

    def owners(self) -> tuple[FabOwner, ...]:
        return ()

    def padstacks(self) -> tuple[FabPadstack, ...]:
        return ()

    def placements(self) -> tuple[FabComponent, ...]:
        return self.components()

    def components(self) -> tuple[FabComponent, ...]:
        return ()

    def packages(self) -> tuple[FabPackage, ...]:
        return ()

    def bodies(self) -> tuple[FabBody, ...]:
        return ()

    def models(self) -> tuple[FabModel, ...]:
        return ()

    def model_bytes(self, model_id: str) -> bytes | None:
        _ = model_id
        return None

    def nets(self) -> tuple[FabNet, ...]:
        return ()

    def stackup(self) -> FabStackup:
        return FabStackup(thickness=1_600_000, rows=(), substacks=())

    def regions(self) -> tuple[FabBoardRegion, ...]:
        return ()

    def appearance(self) -> FabAppearance | None:
        return None

    def repeats(self) -> tuple[FabRepeat, ...]:
        return ()

    def child(self, step: str) -> FabView | None:
        _ = step
        return None

    def bom(self) -> tuple[FabBomLine, ...]:
        return ()

    def fonts(self) -> FabFontReport:
        from kicad_monkey.fab_view_contracts.generated import FabInstalledFonts

        return FabFontReport(
            installed_fonts=FabInstalledFonts(
                kind="standard",
                font_files=(),
                font_folders=(),
            ),
            entries=(),
        )

    def diagnostics(self, scope: str | None = None) -> tuple[FabDiagnostic, ...]:
        _ = scope
        return ()

    def virtual_layer(
        self,
        key: str,
        options: VirtualLayerOptions | None = None,
    ) -> VirtualLayerResult:
        """Compute one on-demand virtual layer for this view."""
        from kicad_monkey.fab.virtual import build_virtual_layer

        return build_virtual_layer(self, key, options)

    def to_step_data(self) -> FabStepData:
        """Materialize this step's answers as a ``FabStepData`` struct."""
        layer_rows = self.layers()
        items = tuple(self.layer(row.key) for row in layer_rows)
        prof = self.profile()
        app = self.appearance()
        return FabStepData(
            board=self.board(),
            layers=layer_rows,
            items=items,
            drill_pairs=self.drill_pairs(),
            holes=self.holes(),
            counterholes=self.counterholes(),
            profile=prof if prof is not None else UNSET,
            repeats=self.repeats(),
            owners=self.owners(),
            padstacks=self.padstacks(),
            components=self.components(),
            packages=self.packages(),
            bodies=self.bodies(),
            models=self.models(),
            nets=self.nets(),
            stackup=self.stackup(),
            regions=self.regions(),
            appearance=app if app is not None else UNSET,
            bom=self.bom(),
            fonts=self.fonts(),
            diagnostics=self.diagnostics(),
        )

    def to_dump(self) -> FabViewA0:
        """Serialize every answered query of this view into a ``FabViewA0``."""
        return FabViewA0(
            schema="kicad_monkey.fab_view.a0",
            context=self.context(),
            steps=(self.to_step_data(),),
        )

    def to_json(self) -> bytes:
        """Serialize this view to canonical UTF-8 JSON bytes."""
        codec: GeneratedStructuralCodec = cast(
            GeneratedStructuralCodec, cached_structural_codec(GeneratedStructuralCodec)
        )
        return codec.encode(FabViewA0.__wn_schema_id__, self.to_dump())

    @classmethod
    def from_json(cls, raw: bytes | str) -> JsonFabView:
        """Reconstruct a read-only ``JsonFabView`` from JSON bytes or text."""
        data = raw.encode("utf-8") if isinstance(raw, str) else raw
        codec: GeneratedStructuralCodec = cast(
            GeneratedStructuralCodec, cached_structural_codec(GeneratedStructuralCodec)
        )
        dump = cast(FabViewA0, codec.decode(FabViewA0.__wn_schema_id__, data))
        return JsonFabView(dump)

    @classmethod
    def from_file(cls, path: str | PathLike[str]) -> JsonFabView:
        """Load a ``JsonFabView`` from a JSON dump file."""
        return cls.from_json(Path(path).read_bytes())


class JsonFabView(FabView):
    """Read-only ``FabView`` backed by a decoded ``FabViewA0`` dump."""

    def __init__(
        self,
        dump: FabViewA0,
        *,
        step_index: int = 0,
        model_payloads: Mapping[str, bytes] | None = None,
    ) -> None:
        self._dump = dump
        self._step = dump.steps[step_index]
        self._items_by_key = {item.key: item for item in self._step.items}
        self._model_payloads = dict(model_payloads or {})
        self._children: dict[str, JsonFabView] = {}
        if step_index == 0 and len(dump.steps) > 1:
            for idx in range(1, len(dump.steps)):
                child_step = dump.steps[idx]
                self._children[child_step.board.step] = JsonFabView(
                    dump, step_index=idx, model_payloads=self._model_payloads
                )

    def context(self) -> FabViewContext:
        return self._dump.context

    def board(self) -> FabBoard:
        return self._step.board

    def layers(self) -> tuple[FabLayer, ...]:
        return self._step.layers

    def layer(self, key: str) -> FabLayerItems:
        return self._items_by_key.get(key, FabLayerItems(key=key))

    def holes(self) -> tuple[FabHole, ...]:
        return self._step.holes

    def counterholes(self) -> tuple[FabCounterhole, ...]:
        return self._step.counterholes

    def drill_pairs(self) -> tuple[FabDrillPair, ...]:
        return self._step.drill_pairs

    def profile(self) -> FabProfile | None:
        prof = self._step.profile
        return None if isinstance(prof, UnsetType) else prof

    def owners(self) -> tuple[FabOwner, ...]:
        return self._step.owners

    def padstacks(self) -> tuple[FabPadstack, ...]:
        return self._step.padstacks

    def components(self) -> tuple[FabComponent, ...]:
        return self._step.components

    def packages(self) -> tuple[FabPackage, ...]:
        return self._step.packages

    def bodies(self) -> tuple[FabBody, ...]:
        return self._step.bodies

    def models(self) -> tuple[FabModel, ...]:
        return self._step.models

    def model_bytes(self, model_id: str) -> bytes | None:
        return self._model_payloads.get(model_id)

    def nets(self) -> tuple[FabNet, ...]:
        return self._step.nets

    def stackup(self) -> FabStackup:
        return self._step.stackup

    def regions(self) -> tuple[FabBoardRegion, ...]:
        return self._step.regions

    def appearance(self) -> FabAppearance | None:
        app = self._step.appearance
        return None if isinstance(app, UnsetType) else app

    def repeats(self) -> tuple[FabRepeat, ...]:
        return self._step.repeats

    def child(self, step: str) -> FabView | None:
        return self._children.get(step)

    def bom(self) -> tuple[FabBomLine, ...]:
        return self._step.bom

    def fonts(self) -> FabFontReport:
        return self._step.fonts

    def diagnostics(self, scope: str | None = None) -> tuple[FabDiagnostic, ...]:
        diags = self._step.diagnostics
        if scope is None:
            return diags
        return tuple(
            d
            for d in diags
            if d.role == scope
            or (not isinstance(d.layer_key, UnsetType) and d.layer_key == scope)
        )


__all__ = [
    "CHILD_MISSING",
    "PROFILE_KEY",
    "FabView",
    "JsonFabView",
    "_listed",
]
