"""Schematic diagnostics that travel beside the Plotter IR.

KiCad Monkey never stops a page or a project for something it does not fully
handle. It draws by KiCad's rule, or by its best rule, and reports a
diagnostic. Diagnostics are kept outside the Plotter IR so the IR stays
comparable with KiCad's own plot.

Severities:

- ``error``: the object was left out;
- ``warning``: the object was drawn by a rule not yet checked against KiCad;
- ``info``: the object was skipped the way KiCad skips it.

The codes and their meaning are shared with the Rust ``KiCadDiagnosticCode``
in ``kicad-monkey-core``. Each code names the KiCad behaviour it follows;
citations are paths in the KiCad source tree.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
import re
from typing import Iterable


class KiCadDiagnosticSeverity(str, Enum):
    """How a diagnostic relates to what was drawn."""

    ERROR = "error"
    WARNING = "warning"
    INFO = "info"


# code -> (severity, KiCad behaviour the code follows)
DIAGNOSTIC_CODES: dict[str, tuple[KiCadDiagnosticSeverity, str]] = {
    "sheet_file_missing": (
        KiCadDiagnosticSeverity.ERROR,
        "A sheet whose file is missing keeps its sheet symbol and gets an "
        "empty page; loading continues "
        "(eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:264-296).",
    ),
    "sheet_file_unreadable": (
        KiCadDiagnosticSeverity.ERROR,
        "A sheet whose file cannot be read or parsed gets an empty page and "
        "the rest of the hierarchy loads; only the root sheet stops KiCad "
        "(eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:269-283). KiCad "
        "Monkey also draws an empty root page instead of stopping.",
    ),
    "sheet_recursion": (
        KiCadDiagnosticSeverity.INFO,
        "A sheet that repeats one of its direct ancestors is not loaded, gets no "
        "page, and its sheet symbol is removed from the parent page "
        "(eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:217-237; "
        "eeschema/sch_sheet_path.cpp:1116-1144).",
    ),
    "uuid_repeated": (
        KiCadDiagnosticSeverity.INFO,
        "A UUID repeated within one file is made unique while loading, by "
        "incrementing it until it is unused "
        "(eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:118-128).",
    ),
    "object_not_drawn": (
        KiCadDiagnosticSeverity.ERROR,
        "KiCad Monkey could not draw this object; it is left out and the rest "
        "of the page is drawn.",
    ),
    "component_unit_repeated": (
        KiCadDiagnosticSeverity.INFO,
        "Several symbols claim the same unit of one reference. KiCad's netlist "
        "takes a multi-unit reference once and keeps one pin per pin number "
        "(eeschema/netlist_exporters/netlist_exporter_base.cpp:231-270,457).",
    ),
    "component_unit_definitions_differ": (
        KiCadDiagnosticSeverity.INFO,
        "Units of one reference use different cached library symbols. Each "
        "unit draws its own; the netlist takes the component's library facts "
        "from its first unit "
        "(eeschema/netlist_exporters/netlist_exporter_base.cpp:254-303).",
    ),
    "project_unreadable": (
        KiCadDiagnosticSeverity.ERROR,
        "The project file could not be read; its settings are left out and "
        "KiCad's defaults are used.",
    ),
    "connectivity_not_compiled": (
        KiCadDiagnosticSeverity.ERROR,
        "KiCad Monkey could not compile the design's connectivity. Every page "
        "is still drawn; nets, terminals and their bindings are left out.",
    ),
    "pin_contact_evidence_differs": (
        KiCadDiagnosticSeverity.WARNING,
        "Drawn pins of one symbol that share a number reach one contact with "
        "different source or no-connect evidence. KiCad's netlist keeps one "
        "pin per number (eeschema/netlist_exporters/netlist_exporter_base.cpp:"
        "402-447); the contact keeps the first pin's evidence. Not yet checked "
        "against KiCad for the no-connect marker. Rust contacts only.",
    ),
    "pin_identity_repeated": (
        KiCadDiagnosticSeverity.WARNING,
        "Drawn pins of one symbol that share a number have no saved pin UUID "
        "to tell them apart and reach different nets. KiCad gives each a new "
        "UUID on load and keeps them apart (eeschema/sch_symbol.cpp:1288-1311); "
        "the compiled graph has no stable identity for the later pin, so its "
        "terminal keeps the first pin's net. The netlist lists every net. "
        "Rust only.",
    ),
    "bus_alias_cycle": (
        KiCadDiagnosticSeverity.WARNING,
        "A bus label's expansion met an alias again inside its own expansion; "
        "the repeated alias is one scalar bus member. KiCad looks a name up as "
        "an alias only where it is a bus group member and configures each "
        "alias member as a label, so a bare member name is a plain net and "
        "aliases cannot loop (eeschema/sch_connection.cpp:184-205). KiCad "
        "Monkey also expands bare alias members, so its members can differ "
        "from KiCad's.",
    ),
}


@dataclass(frozen=True)
class KiCadDiagnostic:
    """One diagnostic about one source object."""

    severity: KiCadDiagnosticSeverity
    code: str
    source_path: str
    object_kind: str
    message: str
    object_uuid: str | None = None
    occurrence: str | None = None

    @classmethod
    def of(
        cls,
        code: str,
        *,
        source_path: str,
        object_kind: str,
        message: str,
        object_uuid: str | None = None,
        occurrence: str | None = None,
    ) -> "KiCadDiagnostic":
        """Create a diagnostic whose severity comes from its code."""
        severity, _ = DIAGNOSTIC_CODES[code]
        return cls(
            severity=severity,
            code=code,
            source_path=source_path,
            object_kind=object_kind,
            message=message,
            object_uuid=object_uuid,
            occurrence=occurrence,
        )

    def sort_key(self) -> tuple[str, str, str, str, str, str]:
        return (
            self.occurrence or "",
            self.source_path,
            self.code,
            self.object_kind,
            self.object_uuid or "",
            self.message,
        )

    def to_dict(self) -> dict[str, str | None]:
        return {
            "severity": self.severity.value,
            "code": self.code,
            "source_path": self.source_path,
            "object_kind": self.object_kind,
            "object_uuid": self.object_uuid,
            "occurrence": self.occurrence,
            "message": self.message,
        }


def sorted_diagnostics(diagnostics: Iterable[KiCadDiagnostic]) -> list[KiCadDiagnostic]:
    """Return diagnostics in the stable order shared with Rust, without repeats."""
    unique = {diagnostic.sort_key(): diagnostic for diagnostic in diagnostics}
    return [unique[key] for key in sorted(unique)]


def increment_uuid_text(value: str) -> str:
    """Increment a hexadecimal UUID by one, keeping its textual width.

    KiCad's ``KIID::Increment`` adds one to the 128-bit value. Dashes and
    width are kept, so source byte offsets stay valid; letter case follows
    KiCad's lowercase form.
    """
    digits = [char for char in value if char != "-"]
    if not digits or any(char not in "0123456789abcdefABCDEF" for char in digits):
        return value
    number = (int("".join(digits), 16) + 1) % (16 ** len(digits))
    text = f"{number:0{len(digits)}x}"
    result = []
    position = 0
    for char in value:
        if char == "-":
            result.append("-")
        else:
            result.append(text[position])
            position += 1
    return "".join(result)


_TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[()]|[^\s()"]+')
# Placed-symbol pin UUIDs written before this version are ignored by KiCad
# (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:4124-4134).
PIN_UUID_MIN_VERSION = 20210126


@dataclass(frozen=True)
class RepeatedUuid:
    """One ``(uuid ...)`` value KiCad would make unique while loading."""

    offset: int
    original: str
    replacement: str
    owner: str


def _uuid_key(value: str) -> str:
    text = value.lower()
    if len(text) == 8 and all(char in "0123456789abcdef" for char in text):
        return "00000000-0000-0000-0000-0000" + text
    return text


def effective_uuid_text(text: str) -> tuple[str, list[RepeatedUuid]]:
    """Apply KiCad's load rule for repeated UUIDs to one schematic file.

    KiCad's parser keeps a set of the UUIDs it has read from the file and
    increments a repeat until it is unused
    (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:118-128). Ellipse
    bodies keep their raw value (:5422), and placed-symbol pin UUIDs in files
    older than 20210126 are ignored (:4124-4134). Replacements keep the
    textual width, so byte offsets into the text stay valid.
    """
    heads: list[str] = []
    expect_head = False
    version: int | None = None
    pending_version = False
    pending_uuid: str | None = None
    used: set[str] = set()
    repeats: list[RepeatedUuid] = []
    pieces: list[str] = []
    cursor = 0
    for match in _TOKEN.finditer(text):
        token = match.group(0)
        if token == "(":
            expect_head = True
            continue
        if token == ")":
            if heads:
                heads.pop()
            expect_head = False
            pending_version = False
            pending_uuid = None
            continue
        if expect_head:
            expect_head = False
            heads.append(token)
            pending_version = token == "version" and len(heads) == 2
            pending_uuid = None
            if token == "uuid":
                parent = heads[-2] if len(heads) >= 2 else ""
                grandparent = heads[-3] if len(heads) >= 3 else ""
                old_pin = (
                    parent == "pin"
                    and grandparent == "symbol"
                    and len(heads) == 4
                    and (version or 0) < PIN_UUID_MIN_VERSION
                )
                pending_uuid = "" if (old_pin or parent in ("ellipse", "ellipse_arc")) else parent
            continue
        if pending_version:
            pending_version = False
            try:
                version = int(token)
            except ValueError:
                version = None
            continue
        if pending_uuid is not None:
            owner = pending_uuid
            pending_uuid = None
            if not owner:
                continue
            quoted = token.startswith('"')
            start = match.start() + (1 if quoted else 0)
            value = token[1:-1] if quoted else token
            key = _uuid_key(value)
            replacement = value
            while key in used:
                replacement = increment_uuid_text(replacement)
                if replacement == value and key in used:
                    break
                key = _uuid_key(replacement)
            used.add(key)
            if replacement != value:
                pieces.append(text[cursor:start])
                pieces.append(replacement)
                cursor = start + len(value)
                repeats.append(RepeatedUuid(start, value, replacement, owner))
    if not repeats:
        return text, []
    pieces.append(text[cursor:])
    return "".join(pieces), repeats


__all__ = [
    "DIAGNOSTIC_CODES",
    "KiCadDiagnostic",
    "KiCadDiagnosticSeverity",
    "PIN_UUID_MIN_VERSION",
    "RepeatedUuid",
    "effective_uuid_text",
    "increment_uuid_text",
    "sorted_diagnostics",
]
