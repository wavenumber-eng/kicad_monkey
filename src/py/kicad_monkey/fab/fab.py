"""High-level ``Fab`` facade for KiCad boards: ``board.fab()`` -> ``Fab``.

Exposes ``view()``, ``to_svg()``, ``to_layer_svgs()``, ``to_gerbers()``,
``to_nc_drill()``, ``to_ipc2581()``, ``to_pnp()``, ``to_bom()``, and
``to_micro_step()`` backed by a shared ``FabView``.
"""

from __future__ import annotations

import csv
import io
from collections.abc import Mapping
from datetime import UTC, datetime
from pathlib import Path
from typing import TYPE_CHECKING, Any, TypeVar, Unpack

import msgspec
from msgspec import Struct

from kicad_monkey.fab.output import FabFile, FabOutput
from kicad_monkey.fab_view_contracts.generated import (
    BomOptions,
    ContextOptions,
    FabBomOptions,
    FabContextOptions,
    FabCopies,
    FabGeometry,
    FabGerberOptions,
    FabIpc2581Options,
    FabNcDrillOptions,
    FabPnpOptions,
    FabSvgOptions,
    FabVariantUse,
    FabViewRequestOptions,
    GerberOptions,
    Ipc2581Options,
    NcDrillOptions,
    PnpOptions,
    SvgOptions,
    ViewRequestOptions,
)

if TYPE_CHECKING:
    from kicad_monkey.fab._fab_micro_step import FabMicroStepOptions
    from kicad_monkey.fab._micro_step import MicroStepStats
    from kicad_monkey.fab.view.queries import FabView
    from kicad_monkey.fab.virtual._types import VirtualLayerOptions

_S = TypeVar("_S", bound=Struct)

ViewOptions = ViewRequestOptions
Geometry = FabGeometry
Copies = FabCopies
VariantUse = FabVariantUse


def decoded_options(
    model: type[_S], raw: Mapping[str, object] | None, *, label: str = "options"
) -> _S:
    """Decode and validate keyword options against a generated msgspec Struct."""
    if not raw:
        return model()
    known = set(model.__struct_fields__)
    unknown = sorted(k for k in raw if k not in known)
    if unknown:
        raise TypeError(f"Unknown {label} keyword(s): {', '.join(unknown)}")
    try:
        return msgspec.convert(dict(raw), type=model, strict=False)
    except msgspec.ValidationError as exc:
        raise ValueError(f"Invalid {label}: {exc}") from exc


def _default_stem(view: FabView, stem: str | None) -> str:
    if stem:
        return stem
    board = view.board()
    if board.name:
        return Path(board.name).stem
    if not isinstance(board.file, msgspec.UnsetType) and board.file:
        return Path(board.file.file_name).stem
    return "board"


class Fab:
    """One KiCad board's fabrication outputs and normalized ``FabView``."""

    def __init__(self, view: FabView, *, stem: str | None = None) -> None:
        self._view = view
        self._stem = stem

    @classmethod
    def from_pcb(
        cls,
        pcb: Any,
        *,
        variant: str | None = None,
        stem: str | None = None,
        moment: datetime | None = None,
    ) -> Fab:
        """Build a shared ``Fab`` facade directly from a :class:`KiCadPcb`."""
        from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView

        view = KiCadFabView(pcb, variant=variant, name=stem, moment=moment)
        return cls(view, stem=stem)

    def view(self, **options: Unpack[ViewRequestOptions]) -> FabView:
        """Return the normalized ``FabView`` for custom lowerings."""
        _ = decoded_options(FabViewRequestOptions, options, label="view")
        return self._view

    def to_svg(
        self,
        *,
        virtual_options: VirtualLayerOptions | None = None,
        **options: Unpack[SvgOptions],
    ) -> FabOutput:
        """Render a composite board SVG from the normalized ``FabView``."""
        from kicad_monkey.fab.svg import SvgWriterOptions, write_svg_board
        from kicad_monkey.fab.virtual import is_virtual_layer_key, virtual_layer_spec

        opts = decoded_options(FabSvgOptions, options, label="svg")
        stem = _default_stem(self._view, self._stem)
        default_colors: dict[str, str] = {
            "PROFILE": "#111827",
            "BOTTOM": "#2563EB",
            "TOP": "#DC2626",
            "BOTTOMOVERLAY": "#0284C7",
            "TOPOVERLAY": "#D97706",
            "TOPSOLDER": "#16A34A",
            "BOTTOMSOLDER": "#15803D",
        }
        if not isinstance(opts.layer_colours, msgspec.UnsetType) and opts.layer_colours:
            default_colors.update({k.upper(): v for k, v in opts.layer_colours.items()})

        if isinstance(opts.layers, msgspec.UnsetType) or not opts.layers:
            layer_keys = [row.key for row in self._view.layers()]
        else:
            layer_keys = list(opts.layers)

        layer_pairs: list[tuple[str, str]] = []
        for lk in layer_keys:
            upper = lk.upper()
            if upper in default_colors:
                color = default_colors[upper]
            elif is_virtual_layer_key(upper):
                color = virtual_layer_spec(upper).default_colour
            else:
                color = "#374151"
            layer_pairs.append((lk, color))

        writer_opts = SvgWriterOptions(
            scale=opts.scale,
            mirror=opts.mirror,
            clip_to_outline=opts.clip_to_outline,
            clip_holes=opts.clip_holes,
            annotate=opts.metadata,
            annotations=()
            if isinstance(opts.annotations, msgspec.UnsetType)
            else tuple(opts.annotations),
            virtual_options=virtual_options,
        )
        holes_colour = (
            None
            if any(lk.upper() == "DRILLS" for lk in layer_keys)
            else default_colors.get("DRILLS", "white")
        )
        img = write_svg_board(
            self._view, layer_pairs, options=writer_opts, holes=holes_colour
        )
        file = FabFile(
            name=f"{stem}.svg",
            data=img.text.encode("utf-8"),
            key=None,
            role="board_svg",
            status="written" if img.text else "empty",
            count=img.written,
            diagnostics=(),
        )
        return FabOutput((file,), (), ())

    def to_layer_svgs(
        self,
        *,
        virtual_options: VirtualLayerOptions | None = None,
        **options: Unpack[SvgOptions],
    ) -> FabOutput:
        """Render one SVG per selected layer (physical and/or virtual)."""
        from kicad_monkey.fab.svg import SvgWriterOptions, write_svg, write_svg_profile
        from kicad_monkey.fab.virtual import is_virtual_layer_key, virtual_layer_spec

        opts = decoded_options(FabSvgOptions, options, label="svg")
        stem = _default_stem(self._view, self._stem)
        colors = (
            {}
            if isinstance(opts.layer_colours, msgspec.UnsetType) or not opts.layer_colours
            else {k.upper(): v for k, v in opts.layer_colours.items()}
        )
        if isinstance(opts.layers, msgspec.UnsetType) or not opts.layers:
            layer_keys = [row.key for row in self._view.layers()]
        else:
            layer_keys = list(opts.layers)

        files: list[FabFile] = []
        for lk in layer_keys:
            upper = lk.upper()
            color = colors.get(upper) or (
                virtual_layer_spec(upper).default_colour
                if is_virtual_layer_key(upper)
                else "#111827"
            )
            writer_opts = SvgWriterOptions(
                color=color,
                scale=opts.scale,
                mirror=opts.mirror,
                clip_to_outline=opts.clip_to_outline,
                clip_holes=opts.clip_holes,
                annotate=opts.metadata,
                annotations=()
                if isinstance(opts.annotations, msgspec.UnsetType)
                else tuple(opts.annotations),
                virtual_options=virtual_options,
            )
            img = (
                write_svg_profile(self._view, options=writer_opts)
                if upper == "PROFILE"
                else write_svg(self._view, lk, options=writer_opts)
            )
            files.append(
                FabFile(
                    name=f"{stem}_{upper}.svg",
                    data=img.text.encode("utf-8"),
                    key=upper,
                    role="layer_svg",
                    status="written" if img.text else "empty",
                    count=img.written,
                    diagnostics=(),
                )
            )
        return FabOutput(tuple(files), (), ())

    def to_gerbers(
        self,
        *,
        virtual_options: VirtualLayerOptions | None = None,
        **options: Unpack[GerberOptions],
    ) -> FabOutput:
        """Render Ucamco Gerber X2/X1 files for physical and virtual layers."""
        import uuid

        from kicad_monkey.fab.gerber._plan import GerberFilePlan
        from kicad_monkey.fab.gerber.view_board import view_gerbers

        opts = decoded_options(FabGerberOptions, options, label="gerber")
        stem = _default_stem(
            self._view, None if isinstance(opts.stem, msgspec.UnsetType) else opts.stem
        )
        plan = GerberFilePlan.of(self._view, stem, opts)
        moment = datetime.now(UTC)
        if not isinstance(opts.creation_date, msgspec.UnsetType) and opts.creation_date:
            moment = datetime.fromisoformat(opts.creation_date)
        same_coord = (
            opts.same_coordinates
            if not isinstance(opts.same_coordinates, msgspec.UnsetType) and opts.same_coordinates
            else str(uuid.uuid4())
        )
        off_nm = (
            (0, 0)
            if isinstance(opts.offset_nm, msgspec.UnsetType)
            else (int(opts.offset_nm[0]), int(opts.offset_nm[1]))
        )
        files = view_gerbers(
            self._view,
            plan.files,
            x2_attributes=opts.x2_attributes,
            datum=opts.datum,
            offset_nm=off_nm,
            decimal_digits=opts.decimal_digits,
            output_set=(same_coord, moment),
            profile_cutouts=opts.profile_cutouts,
            virtual_options=virtual_options,
        )
        diags = tuple(d for f in files for d in f.diagnostics)
        return FabOutput(tuple(files), diags, plan.omitted)

    def to_nc_drill(self, **options: Unpack[NcDrillOptions]) -> FabOutput:
        """Render Excellon NC drill and optional board-edge rout files."""
        from kicad_monkey.fab.drill.board import nc_drill_files

        opts = decoded_options(FabNcDrillOptions, options, label="nc_drill")
        stem = _default_stem(
            self._view, None if isinstance(opts.stem, msgspec.UnsetType) else opts.stem
        )
        files, diags = nc_drill_files(self._view, opts, stem)
        all_diags = tuple(diags) + tuple(d for f in files for d in f.diagnostics)
        return FabOutput(tuple(files), all_diags)

    def to_ipc2581(
        self,
        *,
        virtual_options: VirtualLayerOptions | None = None,
        **options: Unpack[Ipc2581Options],
    ) -> FabOutput:
        """Render schema-valid IPC-2581 Rev B ``.cvg`` XML."""
        from kicad_monkey.fab.ipc2581.lowering import WriterOptions, lower_ipc2581

        opts = decoded_options(FabIpc2581Options, options, label="ipc2581")
        stem = _default_stem(
            self._view, None if isinstance(opts.stem, msgspec.UnsetType) else opts.stem
        )
        creation = (
            opts.creation_date
            if not isinstance(opts.creation_date, msgspec.UnsetType) and opts.creation_date
            else datetime.now(UTC).isoformat(timespec="seconds")
        )
        doc_layers = (
            None
            if isinstance(opts.document_layers, msgspec.UnsetType)
            else tuple(opts.document_layers)
        )
        v_layers = (
            ()
            if isinstance(opts.virtual_layers, msgspec.UnsetType)
            else tuple(opts.virtual_layers)
        )
        writer_opts = WriterOptions(
            step_name=stem,
            creation_date=creation,
            negative_standoffs=opts.negative_standoffs,
            bom=True,
            populate=False,
            document_layers=doc_layers,
            virtual_layers=v_layers,
            virtual_options=virtual_options,
        )
        doc = lower_ipc2581(self._view, writer_opts)
        diags = tuple(doc.diagnostics)
        file = FabFile(
            name=f"{stem}.cvg",
            data=doc.data,
            key=None,
            role="ipc2581",
            status="written" if doc.data else "empty",
            count=doc.count,
            diagnostics=diags,
        )
        return FabOutput((file,), diags)

    def to_pnp(self, **options: Unpack[PnpOptions]) -> FabOutput:
        """Render Pick-and-Place CSV from ``view.components()``."""
        opts = decoded_options(FabPnpOptions, options, label="pnp")
        stem = _default_stem(self._view, self._stem)
        scale = 1e-6 if opts.units == "mm" else 1.0 / 25_400.0
        unit_label = "mm" if opts.units == "mm" else "mil"
        buf = io.StringIO()
        writer = csv.writer(buf, lineterminator="\n")
        writer.writerow(
            [
                "Designator",
                "Footprint",
                f"Center-X({unit_label})",
                f"Center-Y({unit_label})",
                "Layer",
                "Rotation",
                "Comment",
                "Description",
            ]
        )
        count = 0
        for comp in self._view.components():
            if not comp.fitted:
                continue
            x = comp.placement.tx * scale
            y = comp.placement.ty * scale
            rot = comp.rotation / 1000.0
            writer.writerow(
                [
                    comp.designator,
                    comp.footprint or "",
                    f"{x:.4f}",
                    f"{y:.4f}",
                    "TopLayer" if comp.side == "top" else "BottomLayer",
                    f"{rot:.2f}",
                    "" if isinstance(comp.comment, msgspec.UnsetType) else comp.comment,
                    "" if isinstance(comp.description, msgspec.UnsetType) else comp.description,
                ]
            )
            count += 1
        file = FabFile(
            name=f"Pick Place for {stem}.csv",
            data=buf.getvalue().encode("utf-8"),
            key=None,
            role="pick_place",
            status="written" if count else "empty",
            count=count,
        )
        return FabOutput((file,), (), ())

    def to_bom(self, **options: Unpack[BomOptions]) -> FabOutput:
        """Render Bill of Materials CSV from ``view.bom()``."""
        _ = decoded_options(FabBomOptions, options, label="bom")
        stem = _default_stem(self._view, self._stem)
        buf = io.StringIO()
        writer = csv.writer(buf, lineterminator="\n")
        writer.writerow(["Designators", "Quantity", "Comment", "Footprint", "Description"])
        comp_by_id = {c.id: c.designator for c in self._view.components()}
        rows = self._view.bom()
        for row in rows:
            refs = sorted(comp_by_id.get(cid, cid) for cid in row.components)
            writer.writerow(
                [
                    ",".join(refs),
                    row.quantity,
                    row.design_number,
                    row.part_number,
                    row.description,
                ]
            )
        file = FabFile(
            name=f"BOM for {stem}.csv",
            data=buf.getvalue().encode("utf-8"),
            key=None,
            role="bom",
            status="written" if rows else "empty",
            count=len(rows),
        )
        return FabOutput((file,), (), ())

    def to_micro_step(
        self,
        output_path: str | Path,
        options: FabMicroStepOptions | None = None,
    ) -> MicroStepStats:
        """Write a compact, instanced AP242/AP214 Micro-STEP file directly from ``FabView``."""
        from kicad_monkey.fab._fab_micro_step import fab_view_to_micro_step

        out = Path(output_path)
        result = fab_view_to_micro_step(self._view, model_name=out.stem, options=options)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(result.step_text, encoding="utf-8")
        return result.stats


__all__ = [
    "BomOptions",
    "ContextOptions",
    "Copies",
    "Fab",
    "FabContextOptions",
    "FabFile",
    "FabOutput",
    "Geometry",
    "GerberOptions",
    "Ipc2581Options",
    "NcDrillOptions",
    "PnpOptions",
    "SvgOptions",
    "VariantUse",
    "ViewOptions",
    "decoded_options",
]
