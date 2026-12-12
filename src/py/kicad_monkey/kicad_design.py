"""KiCad project and design aggregator.

A :class:`KiCadDesign` ties together the on-disk files that make up a
single KiCad project:

* ``.kicad_pro``: :class:`KiCadProject` with text variables, net settings,
  and the variant catalog.
* ``.kicad_sch``: one or more :class:`KiCadSchematic` instances. The
  parser recurses into sub-sheets via ``Sheetfile``; this class owns the
  top-level entry sheet plus any explicitly-loaded extras.
* ``.kicad_pcb``: a lazy :class:`KiCadPcb`, parsed on first access so
  schematic-only workflows do not pay the PCB parse cost.

The aggregator also provides cross-document ``${VAR}`` resolution.
Title-block text in schematics and boards may reference custom variables
defined under ``text_variables`` in the sidecar project file. KiCad's
built-in sheet and title variables take precedence over same-named
project text variables.
"""

from __future__ import annotations

from dataclasses import dataclass, field, replace
import json
from pathlib import Path
from typing import TYPE_CHECKING, Iterable, Iterator, Optional

from ._api_markers import public_api
from .kicad_project import (
    KiCadProject,
    find_adjacent_kicad_project_path,
)
from .kicad_schematic_occurrence import walk_schematic_occurrences

if TYPE_CHECKING:
    from .kicad_compiled_schematic_graph import KiCadCompiledSchematicGraph
    from .kicad_netlist_model import KiCadNet, KiCadNetlist, KiCadNetlistComponent
    from .kicad_pcb import KiCadPcb
    from .kicad_plotter_ir import KiCadPlotterDocument
    from .kicad_sch_sheet import SchSheet
    from .kicad_schematic import KiCadSchematic


def _path_key(path: Path | str) -> str:
    path_obj = Path(path)
    try:
        return str(path_obj.resolve())
    except (OSError, ValueError):
        return str(path_obj)


def _schematic_source_path(schematic: "KiCadSchematic") -> Path | None:
    source = getattr(schematic, "source_path", None)
    if source is None:
        return None
    if isinstance(source, Path):
        return source
    return Path(str(source))


def _normalize_sheet_path(path: str | None) -> str | None:
    if path is None:
        return None
    text = str(path).strip()
    if not text:
        return "/"
    text = "/" + text.strip("/")
    return "/" if text == "/" else f"{text}/"


def _normalize_sheet_instance_path(path: str | None) -> str | None:
    if path is None:
        return None
    text = str(path).strip()
    if not text:
        return None
    text = "/" + text.strip("/")
    return "/" if text == "/" else text.rstrip("/")


def _join_sheet_path(parent: str, child: str) -> str:
    parent = _normalize_sheet_path(parent) or "/"
    child = str(child or "").strip("/")
    return parent if not child else f"{parent}{child}/"


def _page_number_from_instances(
    instances: Iterable[object] | None,
    target_path: str | None,
) -> int | None:
    normalized_target = _normalize_sheet_instance_path(target_path)
    fallback: int | None = None
    for inst in instances or ():
        page = str(getattr(inst, "page", "") or "")
        if not page.isdigit():
            continue
        page_number = int(page)
        if fallback is None:
            fallback = page_number
        inst_path = _normalize_sheet_instance_path(
            str(getattr(inst, "path", "") or "")
        )
        if normalized_target and inst_path == normalized_target:
            return page_number
    return fallback


def _unit_count(library) -> int:
    if library is None:
        return 1
    units = [int(getattr(sub, "unit", 1) or 0) for sub in getattr(library, "subsymbols", ()) or ()]
    return max(units, default=1)


def _definition_signature(library) -> tuple:
    """What two cached library symbols must share to be the same definition.

    Twin of the Rust ``compatible_definition``: power, jumpers, and each unit
    and body style with its full pin records; cache names do not count.
    """
    subsymbols = []
    for sub in getattr(library, "subsymbols", ()) or ():
        pins = tuple(
            (
                str(getattr(pin, "number", "")),
                str(getattr(pin, "name", "")),
                str(getattr(pin, "electrical_type", "")),
                str(getattr(pin, "graphic_style", "")),
                float(getattr(pin, "at_x", 0.0) or 0.0),
                float(getattr(pin, "at_y", 0.0) or 0.0),
                float(getattr(pin, "at_angle", 0.0) or 0.0),
                float(getattr(pin, "length", 0.0) or 0.0),
                bool(getattr(pin, "hide", False)),
            )
            for pin in getattr(sub, "pins", ()) or ()
        )
        subsymbols.append(
            (int(getattr(sub, "unit", 1) or 0), int(getattr(sub, "style", 1) or 0), pins)
        )
    return (
        bool(getattr(library, "power", False)),
        bool(getattr(library, "duplicate_pin_numbers_are_jumpers", False)),
        repr(getattr(library, "jumper_pin_groups", None)),
        tuple(subsymbols),
    )


@public_api
@dataclass(frozen=True)
class KiCadSchematicInstance:
    """One concrete placement of a schematic in a KiCad hierarchy.

    A single `.kicad_sch` file can appear more than once through repeated
    hierarchical sheets. This record keeps the source schematic together with
    the human sheet path, the KiCad UUID instance path, the parent sheet link,
    and the sheet numbering needed for rendering.
    """

    instance_index: int
    sheet_number: int
    sheet_count: int
    schematic: "KiCadSchematic"
    source_path: Path | None
    sheet_name: str
    sheet_path: str
    sheet_path_uuids: str
    sheet_instance_path: str | None = None
    sheet_symbol: Optional["SchSheet"] = None
    sheet_symbol_uid: str = ""
    sheet_file: str = ""
    parent_sheet_path: str | None = None
    parent_sheet_path_uuids: str | None = None
    parent_sheet_instance_path: str | None = None
    is_top_level: bool = False

    @property
    def source_key(self) -> str:
        """Stable source-file key, falling back to object identity."""
        if self.source_path is None:
            return f"schematic-object:{id(self.schematic)}"
        return _path_key(self.source_path)

    def ir_kwargs(self, *, document_id: str | None = None) -> dict[str, object]:
        """Return keyword arguments for :meth:`KiCadDesign.to_schematic_ir`."""
        resolved_document_id = document_id
        if resolved_document_id is None:
            resolved_document_id = (
                str(getattr(self.schematic, "uuid", "") or "")
                or (self.source_path.stem if self.source_path else "")
                or f"sheet_{self.instance_index}"
            )
        return {
            "sheet_index": self.sheet_number,
            "sheet_count": self.sheet_count,
            "sheet_path": self.sheet_path,
            "sheet_instance_path": self.sheet_instance_path,
            "sheet_name": self.sheet_name,
            "document_id": resolved_document_id,
        }


@public_api
@dataclass
class KiCadDesign:
    """Composed KiCad design: project + schematics + (lazy) PCB.

    Construct via the ``from_*`` classmethods; direct construction is
    supported for tests but won't auto-populate adjacent files.
    """

    project: Optional[KiCadProject] = None
    schematics: list["KiCadSchematic"] = field(default_factory=list)
    pcb_path: Optional[Path] = None
    project_path: Optional[Path] = None
    _pcb: Optional["KiCadPcb"] = field(default=None, repr=False)
    _netlist: Optional["KiCadNetlist"] = field(default=None, repr=False)

    # ------------------------------------------------------------------
    # Constructors
    # ------------------------------------------------------------------

    @classmethod
    @public_api
    def from_file(cls, path: Path | str) -> "KiCadDesign":
        """Load a design from a `.kicad_pro`, `.kicad_sch`, or `.kicad_pcb` path."""
        source_path = Path(path)
        suffix = source_path.suffix.lower()
        if suffix == ".kicad_pro":
            return cls.from_project_file(source_path)
        if suffix == ".kicad_sch":
            return cls.from_schematic_file(source_path)
        if suffix == ".kicad_pcb":
            return cls.from_pcb_file(source_path)
        raise ValueError(
            f"unsupported KiCad design file suffix {source_path.suffix!r}; "
            "expected .kicad_pro, .kicad_sch, or .kicad_pcb"
        )

    @classmethod
    @public_api
    def from_project_file(cls, path: Path | str) -> "KiCadDesign":
        """Load `.kicad_pro` and any adjacent top-level `.kicad_sch` /
        `.kicad_pcb` (matched by stem). Sub-sheets are pulled in
        recursively via the schematic parser.
        """
        from .kicad_schematic import KiCadSchematic

        project_path = Path(path)
        project = KiCadProject.from_file(project_path)

        stem = project_path.stem
        parent = project_path.parent
        sch_candidate = parent / f"{stem}.kicad_sch"
        pcb_candidate = parent / f"{stem}.kicad_pcb"

        schematics: list[KiCadSchematic] = []
        if sch_candidate.is_file():
            schematics.append(KiCadSchematic.load_page(sch_candidate))

        pcb_path = pcb_candidate if pcb_candidate.is_file() else None

        return cls(
            project=project,
            schematics=schematics,
            pcb_path=pcb_path,
            project_path=project_path,
        )

    @classmethod
    @public_api
    def from_schematic_file(cls, path: Path | str) -> "KiCadDesign":
        """Load a `.kicad_sch` (with recursive sub-sheets) and any
        adjacent `.kicad_pro` discovered by stem / single-sibling rule.
        """
        from .kicad_schematic import KiCadSchematic

        sch_path = Path(path)
        sch = KiCadSchematic.load_page(sch_path)
        project_path = find_adjacent_kicad_project_path(sch_path)
        project = KiCadProject.from_file(project_path) if project_path else None
        return cls(
            project=project,
            schematics=[sch],
            pcb_path=None,
            project_path=project_path,
        )

    @classmethod
    @public_api
    def from_pcb_file(cls, path: Path | str) -> "KiCadDesign":
        """Load a `.kicad_pcb` (lazily) and any adjacent `.kicad_pro`
        discovered by stem / single-sibling rule.
        """
        pcb_path = Path(path)
        project_path = find_adjacent_kicad_project_path(pcb_path)
        project = KiCadProject.from_file(project_path) if project_path else None
        return cls(
            project=project,
            schematics=[],
            pcb_path=pcb_path,
            project_path=project_path,
        )

    # ------------------------------------------------------------------
    # Convenience accessors
    # ------------------------------------------------------------------

    @property
    def text_variables(self) -> dict[str, str]:
        """Project-scoped ``${VAR}`` substitutions.

        Empty dict when no `.kicad_pro` is associated. Returns a copy
        so callers can mutate freely without poisoning the project's
        own dict.
        """
        if self.project is None:
            return {}
        return dict(self.project.text_variables)

    @property
    def pcb(self) -> Optional["KiCadPcb"]:
        """Loaded :class:`KiCadPcb`, parsing on first access."""
        if self._pcb is not None:
            return self._pcb
        if self.pcb_path is None:
            return None
        from .kicad_pcb import KiCadPcb

        self._pcb = KiCadPcb(self.pcb_path)
        return self._pcb

    @property
    def top_schematic(self) -> Optional["KiCadSchematic"]:
        """First-loaded entry-point schematic, if any."""
        return self.schematics[0] if self.schematics else None

    @public_api
    @property
    def root_sheet_name(self) -> str:
        """The root sheet's name as KiCad 10.0.8 loads the design.

        ``${SHEETNAME}`` shows it on the root page: the project's top-level
        sheet entry for the root schematic, the project name for a project
        without one, or "Root" (:meth:`KiCadProject.root_sheet_name`). A
        design without a project is "Root", as KiCad's default project names
        no sheet. Twin of the Rust ``SchematicBundleIndex::root_sheet_name``.
        """
        from .kicad_project import ROOT_SHEET_DEFAULT_NAME

        top = self.top_schematic
        root_path = _schematic_source_path(top) if top is not None else None
        if self.project is None or root_path is None:
            return ROOT_SHEET_DEFAULT_NAME
        project_path = self.project_path or self.project.project_path
        project_dir = project_path.parent if project_path is not None else root_path.parent
        try:
            relative = root_path.resolve().relative_to(project_dir.resolve()).as_posix()
        except ValueError:
            relative = root_path.name
        return self.project.root_sheet_name(
            relative,
            project_name=project_path.stem if project_path is not None else None,
        )

    @public_api
    def iter_schematics(self) -> Iterator["KiCadSchematic"]:
        """Iterate over schematics owned by this design."""
        return iter(self.schematics)

    @public_api
    def iter_schematic_instances(self) -> Iterator[KiCadSchematicInstance]:
        """Iterate concrete schematic placements in hierarchy order.

        Unlike :meth:`iter_schematics`, this expands repeated hierarchical
        sheet placements. A reused child sheet therefore yields one
        :class:`KiCadSchematicInstance` per occurrence.
        """
        yield from self.schematic_instances()

    @public_api
    def schematic_instances(self) -> list[KiCadSchematicInstance]:
        """Return concrete schematic placements in hierarchy order."""
        top = self.top_schematic
        if top is None:
            return []

        instances: list[KiCadSchematicInstance] = []
        for occurrence in walk_schematic_occurrences(top):
            sheet = occurrence.sheet_symbol
            page_instances = (
                getattr(top, "sheet_instances", ())
                if sheet is None
                else getattr(sheet, "instances", ())
            )
            parent = occurrence.parent
            source_path = _schematic_source_path(occurrence.schematic)
            instances.append(
                KiCadSchematicInstance(
                    instance_index=occurrence.index,
                    sheet_number=_page_number_from_instances(
                        page_instances,
                        occurrence.sheet_instance_path,
                    )
                    or occurrence.index,
                    sheet_count=0,
                    schematic=occurrence.schematic,
                    source_path=source_path,
                    sheet_name=occurrence.sheet_name,
                    sheet_path=occurrence.sheet_path,
                    sheet_path_uuids=occurrence.sheet_path_uuids,
                    sheet_instance_path=occurrence.sheet_instance_path,
                    sheet_symbol=sheet,
                    sheet_symbol_uid=(sheet.uuid or "") if sheet is not None else "",
                    sheet_file=occurrence.sheet_file,
                    parent_sheet_path=parent.sheet_path if parent is not None else None,
                    parent_sheet_path_uuids=(
                        parent.sheet_path_uuids if parent is not None else None
                    ),
                    parent_sheet_instance_path=(
                        parent.sheet_instance_path if parent is not None else None
                    ),
                    is_top_level=sheet is None,
                )
            )

        sheet_count = len(instances)
        return [
            replace(instance, sheet_count=sheet_count)
            for instance in instances
        ]

    @public_api
    def find_schematic_instances(
        self,
        *,
        schematic: Optional["KiCadSchematic"] = None,
        source_path: Path | str | None = None,
        sheet_path: str | None = None,
        sheet_instance_path: str | None = None,
        sheet_name: str | None = None,
    ) -> list[KiCadSchematicInstance]:
        """Find hierarchy instances by schematic object, source path, or sheet path."""
        source_key = _path_key(source_path) if source_path is not None else None
        normalized_sheet_path = _normalize_sheet_path(sheet_path)
        normalized_instance_path = _normalize_sheet_instance_path(sheet_instance_path)
        matches: list[KiCadSchematicInstance] = []
        for instance in self.iter_schematic_instances():
            if schematic is not None and instance.schematic is not schematic:
                continue
            if source_key is not None and instance.source_key != source_key:
                continue
            if (
                normalized_sheet_path is not None
                and _normalize_sheet_path(instance.sheet_path) != normalized_sheet_path
            ):
                continue
            if (
                normalized_instance_path is not None
                and _normalize_sheet_instance_path(instance.sheet_instance_path)
                != normalized_instance_path
            ):
                continue
            if sheet_name is not None and instance.sheet_name != sheet_name:
                continue
            matches.append(instance)
        return matches

    @public_api
    def schematic_instances_for(
        self,
        schematic_or_path: "KiCadSchematic | Path | str",
    ) -> list[KiCadSchematicInstance]:
        """Return every hierarchy use of a schematic object or source file."""
        if isinstance(schematic_or_path, (str, Path)):
            return self.find_schematic_instances(source_path=schematic_or_path)
        return self.find_schematic_instances(schematic=schematic_or_path)

    @public_api
    def child_schematic_instances(
        self,
        instance_or_sheet_path: KiCadSchematicInstance | str,
    ) -> list[KiCadSchematicInstance]:
        """Return immediate child schematic instances for a hierarchy instance."""
        instances = self.schematic_instances()
        parent = self._schematic_instance_from_reference(instance_or_sheet_path, instances)
        parent_sheet_path = (
            parent.sheet_path
            if parent is not None
            else _normalize_sheet_path(str(instance_or_sheet_path))
        )
        return [
            instance
            for instance in instances
            if _normalize_sheet_path(instance.parent_sheet_path) == parent_sheet_path
        ]

    @public_api
    def parent_schematic_instance(
        self,
        instance_or_sheet_path: KiCadSchematicInstance | str,
    ) -> KiCadSchematicInstance | None:
        """Return the parent hierarchy instance for a schematic instance."""
        instances = self.schematic_instances()
        child = self._schematic_instance_from_reference(instance_or_sheet_path, instances)
        if child is None or child.parent_sheet_path is None:
            return None
        parent_path = _normalize_sheet_path(child.parent_sheet_path)
        for instance in instances:
            if _normalize_sheet_path(instance.sheet_path) == parent_path:
                return instance
        return None

    @public_api
    def add_schematic(self, schematic: "KiCadSchematic") -> "KiCadSchematic":
        """Append a schematic to this design."""
        self.schematics.append(schematic)
        self._netlist = None
        return schematic

    @public_api
    def remove_schematic(self, schematic: "KiCadSchematic") -> bool:
        """Remove a schematic by identity."""
        for index, candidate in enumerate(self.schematics):
            if candidate is schematic:
                del self.schematics[index]
                self._netlist = None
                return True
        return False

    @public_api
    def iter_objects(self, *, include_pcb: bool = True) -> Iterator[object]:
        """Iterate over project, schematic, and optional PCB documents."""
        if self.project is not None:
            yield self.project
        yield from self.schematics
        if include_pcb:
            pcb = self.pcb
            if pcb is not None:
                yield pcb

    @public_api
    @property
    def objects(self):
        """Live read-only query view over design-owned documents."""
        from .kicad_object_collection import KiCadObjectCollection

        return KiCadObjectCollection(lambda: self.iter_objects(), owner=self)

    # ------------------------------------------------------------------
    # IR convenience
    # ------------------------------------------------------------------

    @public_api
    def schematic_diagnostics(self) -> list:
        """What loading repaired instead of stopping, for every loaded file.

        Repeated UUIDs made unique, and sheets whose page is empty because
        their file is missing, unreadable or repeats an ancestor; see
        :mod:`kicad_monkey.kicad_diagnostics`. Stable shared order.
        """
        from .kicad_diagnostics import sorted_diagnostics

        seen: set[int] = set()
        pending = list(self.schematics)
        found = []
        while pending:
            schematic = pending.pop()
            if id(schematic) in seen:
                continue
            seen.add(id(schematic))
            found.extend(getattr(schematic, "load_diagnostics", ()) or ())
            pending.extend((getattr(schematic, "sub_schematics", {}) or {}).values())
        return sorted_diagnostics(found)

    @public_api
    def netlist_diagnostics(self) -> list:
        """Info diagnostics for what KiCad's netlist does with multi-unit parts.

        Twin of the Rust compilation: a unit claimed by several symbols
        (``component_unit_repeated``) and units of one reference that use
        different cached library symbols (``component_unit_definitions_differ``).
        KiCad's netlist takes a multi-unit reference once, keeps one pin per pin
        number and lets each unit draw its own cached symbol
        (eeschema/netlist_exporters/netlist_exporter_base.cpp:231-303,457).

        A netlist that does not compile is reported as
        ``connectivity_not_compiled``; pages draw without it either way. A
        bus alias met again inside its own expansion is reported as
        ``bus_alias_cycle``.
        """
        from .kicad_diagnostics import KiCadDiagnostic, sorted_diagnostics
        from .kicad_netlist_compiler import (
            _resolve_instance_reference,
            _resolve_instance_unit,
        )

        found = []
        try:
            self.to_netlist()
            found.extend(getattr(self, "_compile_diagnostics", ()) or ())
        except Exception as error:  # noqa: BLE001 - pages draw without the netlist
            top = self.top_schematic
            top_path = _schematic_source_path(top) if top is not None else None
            found.append(
                KiCadDiagnostic.of(
                    "connectivity_not_compiled",
                    source_path=str(top_path or ""),
                    object_kind="schematic",
                    message=(
                        f"connectivity was not compiled ({error}); "
                        "pages are drawn without nets"
                    ),
                )
            )
        instances = self.schematic_instances()
        legacy_references: dict[str, str] = {}
        legacy_units: dict[str, int] = {}
        seen: set[int] = set()
        for instance in instances:
            if id(instance.schematic) in seen:
                continue
            seen.add(id(instance.schematic))
            for row in getattr(instance.schematic, "symbol_instances", ()) or ():
                path = (getattr(row, "path", "") or "").rstrip("/")
                if path and getattr(row, "reference", ""):
                    legacy_references.setdefault(path, row.reference)
                if path:
                    legacy_units.setdefault(path, int(getattr(row, "unit", 1) or 1))
        groups: dict[str, list] = {}
        for instance in instances:
            schematic = instance.schematic
            canonical = (instance.sheet_instance_path or "").rstrip("/") or None
            for symbol in getattr(schematic, "symbols", ()) or ():
                library = schematic.get_lib_symbol_for_symbol(symbol)
                reference = _resolve_instance_reference(
                    symbol,
                    instance.sheet_path_uuids,
                    legacy_lookup=legacy_references,
                    canonical_path=canonical,
                )
                if not reference or reference.startswith("#") or _unit_count(library) <= 1:
                    continue
                unit = _resolve_instance_unit(
                    symbol,
                    instance.sheet_path_uuids,
                    legacy_unit_lookup=legacy_units,
                    canonical_path=canonical,
                )
                groups.setdefault(reference, []).append((instance, symbol, unit, library))
        for reference, rows in groups.items():
            units: set[int] = set()
            signatures = set()
            for instance, symbol, unit, library in rows:
                if library is not None:
                    signatures.add(_definition_signature(library))
                if unit in units:
                    found.append(
                        KiCadDiagnostic.of(
                            "component_unit_repeated",
                            source_path=str(instance.source_path or ""),
                            object_kind="symbol",
                            object_uuid=str(getattr(symbol, "uuid", "") or "") or None,
                            occurrence=instance.sheet_instance_path or instance.sheet_path_uuids,
                            message=f"{reference} unit {unit} is also claimed by another symbol",
                        )
                    )
                units.add(unit)
            if len(signatures) > 1:
                instance, symbol, _, _ = rows[0]
                found.append(
                    KiCadDiagnostic.of(
                        "component_unit_definitions_differ",
                        source_path=str(instance.source_path or ""),
                        object_kind="symbol",
                        object_uuid=str(getattr(symbol, "uuid", "") or "") or None,
                        occurrence=instance.sheet_instance_path or instance.sheet_path_uuids,
                        message=f"units of {reference} use different cached library symbols",
                    )
                )
        return sorted_diagnostics(found)

    def to_schematic_ir(
        self,
        schematic: Optional["KiCadSchematic"] = None,
        *,
        sheet_index: int = 1,
        sheet_count: int = 1,
        sheet_path: str = "/",
        sheet_instance_path: Optional[str] = None,
        sheet_name: str = "",
        document_id: Optional[str] = None,
        extra_vars: Optional[dict] = None,
        diagnostics: Optional[list] = None,
    ) -> "KiCadPlotterDocument":
        """Convert a schematic to a :class:`KiCadPlotterDocument` with
        ``project_vars`` automatically populated from the project's
        ``text_variables``.

        ``extra_vars`` overrides project-level text variables when
        supplied. KiCad built-in sheet/title variables still take
        precedence over same-named project text variables. If
        ``schematic`` is ``None`` the design's :attr:`top_schematic`
        is used. The root page without a ``sheet_name`` takes
        :attr:`root_sheet_name`.
        """
        from .kicad_schematic_to_ir import schematic_to_ir

        target = schematic if schematic is not None else self.top_schematic
        if target is None:
            raise ValueError(
                "no schematic supplied and design has no top schematic loaded"
            )
        if not sheet_name and sheet_path == "/" and target is self.top_schematic:
            sheet_name = self.root_sheet_name

        merged: dict[str, str] = self.text_variables
        if extra_vars:
            merged.update({str(k): str(v) for k, v in extra_vars.items()})

        source_path = None
        if getattr(target, "source_path", None) is not None:
            source_path = str(target.source_path)

        return schematic_to_ir(
            target,
            source_path=source_path,
            document_id=document_id,
            sheet_index=sheet_index,
            sheet_count=sheet_count,
            sheet_path=sheet_path,
            sheet_instance_path=sheet_instance_path,
            sheet_name=sheet_name,
            project_vars=merged,
            diagnostics=diagnostics,
        )

    @public_api
    def to_schematic_instance_ir(
        self,
        instance: KiCadSchematicInstance,
        *,
        document_id: str | None = None,
        extra_vars: Optional[dict] = None,
        diagnostics: Optional[list] = None,
    ) -> "KiCadPlotterDocument":
        """Convert one concrete schematic hierarchy instance to plotter IR.

        When ``diagnostics`` is a list, the page's diagnostics are appended to
        it, beside the IR: what loading repaired in the page's file and every
        object the plotter left out. They never enter the IR.
        """
        from dataclasses import replace as _replace

        address = instance.sheet_instance_path or instance.sheet_path_uuids
        page_diagnostics: Optional[list] = [] if diagnostics is not None else None
        document = self.to_schematic_ir(
            schematic=instance.schematic,
            sheet_index=instance.sheet_number,
            sheet_count=instance.sheet_count,
            sheet_path=instance.sheet_path,
            sheet_instance_path=instance.sheet_instance_path,
            # KiCad names the root sheet when it loads the design; the
            # instance keeps the file stem as its label.
            sheet_name=self.root_sheet_name if instance.is_top_level else instance.sheet_name,
            document_id=document_id
            if document_id is not None
            else str(instance.ir_kwargs()["document_id"]),
            extra_vars=extra_vars,
            diagnostics=page_diagnostics,
        )
        if diagnostics is not None and page_diagnostics is not None:
            loaded = getattr(instance.schematic, "load_diagnostics", ()) or ()
            diagnostics.extend(
                _replace(row, occurrence=address) for row in [*loaded, *page_diagnostics]
            )
        return document

    @public_api
    def to_pcb_ir(
        self,
        *,
        document_id: Optional[str] = None,
    ) -> "KiCadPlotterDocument":
        """Convert the associated PCB to plotter IR."""
        pcb = self.pcb
        if pcb is None:
            raise ValueError("design has no PCB loaded or associated")
        source_path = str(self.pcb_path) if self.pcb_path is not None else None
        return pcb.to_ir(source_path=source_path, document_id=document_id)

    @public_api
    def to_pcb_svg(self, **kwargs) -> str:
        """Render the associated PCB to SVG."""
        pcb = self.pcb
        if pcb is None:
            raise ValueError("design has no PCB loaded or associated")
        return pcb.to_svg(**kwargs)


    # ------------------------------------------------------------------
    # Netlist API
    # ------------------------------------------------------------------

    def to_netlist(self) -> "KiCadNetlist":
        """Compile (and cache) the unified design netlist.

        Walks the entry-point schematic recursively via
        :func:`compile_design_connectivity`, returning a fully-populated
        :class:`KiCadNetlist` (nets / components / libparts /
        design_metadata.sheets). Subsequent calls return the cached
        instance — call :meth:`refresh_netlist` to discard the cache
        and recompile (useful when the underlying schematics have been
        edited in place).

        Raises:
            ValueError: when the design has no top schematic loaded.
        """
        if self._netlist is None:
            self._netlist = self._compile_netlist()
        return self._netlist

    def refresh_netlist(self) -> "KiCadNetlist":
        """Discard the cached netlist and recompile from scratch."""
        self._netlist = None
        return self.to_netlist()

    def to_netlist_and_graph(
        self,
    ) -> tuple[KiCadNetlist, KiCadCompiledSchematicGraph]:
        """The netlist and the compiled schematic graph from one
        connectivity compile.

        Same results as :meth:`to_netlist` (including its cache) and
        :func:`~kicad_monkey.kicad_compiled_schematic_graph.build_compiled_schematic_graph`,
        without compiling the design twice.
        """
        from .kicad_compiled_schematic_graph import build_compiled_schematic_graph
        from .kicad_netlist_design import compile_design_connectivity

        connectivity = (
            compile_design_connectivity(self) if self.top_schematic is not None else None
        )
        if self._netlist is None:
            self._netlist = self._compile_netlist(connectivity)
        graph = build_compiled_schematic_graph(self, connectivity=connectivity)
        return self._netlist, graph

    def to_kicad_netlist_sexpr(
        self,
        *,
        tool: str = "kicad_monkey",
        date: Optional[str] = None,
    ) -> str:
        """Render the design as a kicad-cli–style ``(export ...)`` netlist.

        The ``(source ...)`` line is filled with the top schematic's
        absolute path when known. ``tool`` and ``date`` mirror
        :func:`to_kicad_sexpr` semantics — pass ``date=""`` to suppress
        the timestamp (useful for byte-stable test goldens).
        """
        from .kicad_netlist_kicadsexpr import to_kicad_sexpr

        netlist = self.to_netlist()
        source_path = ""
        top = self.top_schematic
        if top is not None and getattr(top, "source_path", None) is not None:
            source_path = str(top.source_path)
        return to_kicad_sexpr(
            netlist,
            source_path=source_path,
            tool=tool,
            date=date,
        )

    def to_netlist_json(self) -> dict:
        """Render the design as a KiCad-native netlist JSON payload."""
        from .kicad_design_json import kicad_netlist_to_json

        return kicad_netlist_to_json(self.to_netlist())

    def to_json(
        self,
        include_indexes: bool = True,
        *,
        include_pcb: bool = True,
    ) -> dict:
        """Render a KiCad-native design JSON payload.

        The payload uses KiCad-owned schema IDs and includes project, sheet,
        component, net, variant, and optional index sections.

        When ``include_pcb`` is false, board-backed sections such as ``pnp``
        are omitted and a lazily attached PCB is not materialized. Default
        ``True`` preserves the historical full-design JSON contract.
        """
        from .kicad_design_json import kicad_design_to_json

        return kicad_design_to_json(
            self,
            include_indexes=include_indexes,
            include_pcb=include_pcb,
        )

    def to_json_text(
        self,
        *,
        include_indexes: bool = True,
        include_pcb: bool = True,
        indent: int = 2,
    ) -> str:
        """Render :meth:`to_json` as formatted JSON text.

        ``include_pcb`` is forwarded to :meth:`to_json` so schematic-only
        consumers can skip board materialization on the text path as well.
        """
        return json.dumps(
            self.to_json(
                include_indexes=include_indexes,
                include_pcb=include_pcb,
            ),
            indent=indent,
            ensure_ascii=False,
        ) + "\n"

    def save_json(
        self,
        path: Path | str,
        *,
        include_indexes: bool = True,
        include_pcb: bool = True,
        indent: int = 2,
    ) -> None:
        """Write :meth:`to_json_text` to disk.

        ``include_pcb`` is forwarded to :meth:`to_json_text` / :meth:`to_json`.
        """
        Path(path).write_text(
            self.to_json_text(
                include_indexes=include_indexes,
                include_pcb=include_pcb,
                indent=indent,
            ),
            encoding="utf-8",
        )

    def to_kicad_netlist_json(self) -> dict:
        """Render the internal netlist as a KiCad-native raw JSON payload."""
        from .kicad_design_json import kicad_netlist_to_json

        return kicad_netlist_to_json(self.to_netlist())

    def get_net(self, name: str) -> Optional["KiCadNet"]:
        """Look up a compiled net by name."""
        return self.to_netlist().get_net(name)

    def get_component(self, reference: str) -> Optional["KiCadNetlistComponent"]:
        """Look up a component by reference designator."""
        return self.to_netlist().get_component(reference)

    # ------------------------------------------------------------------
    # Internal
    # ------------------------------------------------------------------

    def _schematic_instance_from_reference(
        self,
        instance_or_path: KiCadSchematicInstance | str,
        instances: list[KiCadSchematicInstance],
    ) -> KiCadSchematicInstance | None:
        if isinstance(instance_or_path, KiCadSchematicInstance):
            return instance_or_path
        normalized_sheet_path = _normalize_sheet_path(str(instance_or_path))
        normalized_instance_path = _normalize_sheet_instance_path(str(instance_or_path))
        for instance in instances:
            if _normalize_sheet_path(instance.sheet_path) == normalized_sheet_path:
                return instance
            if (
                normalized_instance_path is not None
                and _normalize_sheet_instance_path(instance.sheet_instance_path)
                == normalized_instance_path
            ):
                return instance
        return None

    def _compile_netlist(self, connectivity: tuple | None = None) -> KiCadNetlist:
        from .kicad_netlist_design import (
            compile_design_connectivity,
            design_netlist_from_compiled,
        )
        from .kicad_netlist_project import apply_project_net_classes

        if self.top_schematic is None:
            raise ValueError(
                "cannot compile netlist: design has no top schematic loaded"
            )

        # Multi-unit ref suffixing follows the project's schematic settings;
        # see _design_subpart_settings.
        compiled, nets = connectivity or compile_design_connectivity(self)
        diagnostics: list = []
        netlist = design_netlist_from_compiled(
            compiled, nets, self.text_variables, diagnostics=diagnostics
        )
        self._compile_diagnostics = diagnostics
        # Project-side net classes are applied when a .kicad_pro is loaded.
        apply_project_net_classes(netlist, self.project)
        return netlist


__all__ = ["KiCadDesign", "KiCadSchematicInstance"]
