"""LLM-first summary, consolidated notes, and flat BOM for KiCad design-review bundles.

Mirrors the Altium Cruncher D0 ``review_summary.json``, ``bom.csv``, and
``notes.json`` contracts using pure-Python ``kicad_monkey`` models.
"""

from __future__ import annotations

import csv
import io
import re
from collections import defaultdict
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from kicad_monkey import KiCadDesign
    from kicad_monkey.kicad_netlist_model import KiCadNetlist

REVIEW_SUMMARY_SCHEMA = "kicad_cruncher.design_review_summary.a0"
CONSOLIDATED_NOTES_SCHEMA = "kicad_cruncher.design_review_notes.a0"

BOM_COLUMNS: tuple[str, ...] = (
    "Designator",
    "Value",
    "Footprint",
    "Manufacturer",
    "MPN",
    "Supplier",
    "SPN",
    "Description",
    "Sheet",
    "DNP",
)

_PARAM_ALIASES: dict[str, tuple[str, ...]] = {
    "manufacturer": (
        "Manufacturer",
        "Manufacturer 1",
        "Manufacturer_Name",
        "Mfr",
        "MFG",
        "MFG_NAME",
        "Manufacturer Name",
    ),
    "mpn": (
        "Manufacturer Part Number",
        "Manufacturer Part Number 1",
        "Manufacturer_Part_Number",
        "MPN",
        "Mfr Part Number",
        "Mfr_Part_Number",
        "MFG_PART_NUM",
        "Part Number",
    ),
    "supplier": (
        "Supplier 1",
        "Supplier",
        "Vendor",
        "Distributor",
    ),
    "supplier_part": (
        "Supplier Part Number 1",
        "Supplier Part Number",
        "SPN",
        "LCSC",
        "LCSC Part",
        "LCSC Part #",
        "JLCPCB Part #",
        "DigiKey Part Number",
        "Mouser Part Number",
    ),
}

_POWER_NET_RE = re.compile(
    r"^(?:"
    r"[ADPS]?GND(?:_[A-Z0-9]+)*|CHASSIS_?GND(?:_[A-Z0-9]+)*|EARTH(?:_[A-Z0-9]+)*|"
    r"[AD]?VSS(?:_[A-Z0-9]+)*|"
    r"[ADP]?VDD(?:_[A-Z0-9]+)*|[ADP]?VCC(?:_[A-Z0-9]+)*|"
    r"VBAT(?:_[A-Z0-9]+)*|VBUS(?:_[A-Z0-9]+)*|VIN(?:_[A-Z0-9]+)*|VOUT(?:_[A-Z0-9]+)*|"
    r"VREF(?:_[A-Z0-9]+)*|VSYS(?:_[A-Z0-9]+)*|VREG(?:_[A-Z0-9]+)*|VPP(?:_[A-Z0-9]+)*|VEE(?:_[A-Z0-9]+)*|"
    r"[+-]?\d+(?:V\d*|\.\d+V)(?:_[A-Z0-9]+)*|"
    r"P\d+V\d+(?:_[A-Z0-9]+)*"
    r")$",
    re.IGNORECASE,
)

_NON_POWER_SIGNAL_SUFFIX_RE = re.compile(
    r"(?:^|_)(?:"
    r"ON|OFF|EN|ENA|ENABLE|DIS|DISABLE|SHDN|SHUTDOWN|"
    r"FB|FEEDBACK|CSN|CSP|SENSE|SNS|MON|MONITOR|MEAS|DET|DETECT|"
    r"PG|PGOOD|PGD|POK|GOOD|OK|RDY|READY|"
    r"FLT|FAULT|ERR|ERROR|ALERT|IRQ|INT|STAT|STATUS|FLAG|"
    r"CTRL|CTL|CMD|SW|SWITCH|GATE|DRV|DRIVE|PWM|COMP|BST|BOOT|"
    r"RST|RESET|SYNC|CLK|SEL|MODE|LIM|ILIM|OVP|UVP|UVLO|OCP|TEMP|NTC|CHG|CHRG|PROG|ISET|VSET"
    r")(?:\d+|_N|_B|_L|_H)?$",
    re.IGNORECASE,
)

_NC_PIN_NAME_RE = re.compile(r"^(?:N/?C|DNC|NO_?CONNECT)\d*$", re.IGNORECASE)
_DIFF_PAIR_SUFFIXES: tuple[tuple[str, str], ...] = (
    ("_P", "_N"),
    ("_DP", "_DN"),
    ("_POS", "_NEG"),
    ("+", "-"),
)
_DESIGNATOR_SPLIT_RE = re.compile(r"(\d+)")


def designator_sort_key(designator: str) -> tuple[tuple[int, int | str], ...]:
    """Natural sort key for component designators (R1, R2, R10, U1)."""
    parts: list[tuple[int, int | str]] = []
    for chunk in _DESIGNATOR_SPLIT_RE.split(designator.strip()):
        if not chunk:
            continue
        if chunk.isdigit():
            parts.append((1, int(chunk)))
        else:
            parts.append((0, chunk.casefold()))
    return tuple(parts)


def _designator_prefix(designator: str) -> str:
    match = re.match(r"^[A-Za-z]+", designator.strip())
    return match.group(0).upper() if match else ""


def _lookup_alias(params: Mapping[str, str], field: str) -> str:
    aliases = _PARAM_ALIASES.get(field, ())
    folded = {k.casefold(): str(v).strip() for k, v in params.items() if v and str(v).strip()}
    for alias in aliases:
        value = folded.get(alias.casefold())
        if value:
            return value
    return ""


def _clean_net_tail(net_name: str) -> str:
    """Strip leading KiCad hierarchy path (e.g. ``/Power/+3V3`` -> ``+3V3``)."""
    clean = net_name.strip()
    if "/" in clean:
        tail = clean.rsplit("/", 1)[-1].strip()
        if tail:
            return tail
    return clean


def is_non_power_signal_name(net_name: str) -> bool:
    """Return True if a net name carries a control/enable/feedback/sense suffix."""
    return bool(_NON_POWER_SIGNAL_SUFFIX_RE.search(_clean_net_tail(net_name)))


def is_power_net_name(net_name: str) -> bool:
    """Return True if a net name looks like a genuine power or ground rail."""
    clean = _clean_net_tail(net_name)
    if not clean or is_non_power_signal_name(clean):
        return False
    return bool(_POWER_NET_RE.match(clean))


def _pin_label(designator: str, pin_num: str, pin_name: str) -> str:
    num = pin_num.strip()
    name = pin_name.strip()
    if num and name and name != num and name != "~":
        return f"{designator}.{num}({name})"
    if num:
        return f"{designator}.{num}"
    if name and name != "~":
        return f"{designator}.{name}"
    return designator


def _component_sheets_by_ref(design: KiCadDesign, netlist: KiCadNetlist) -> dict[str, list[str]]:
    """Map reference designator -> sorted unique schematic sheet filenames."""
    sheet_file_by_uuid_path: dict[str, str] = {}
    for inst in design.schematic_instances():
        filename = (
            Path(str(inst.source_path)).name
            if inst.source_path is not None
            else (f"{inst.sheet_name}.kicad_sch" if inst.sheet_name else "root.kicad_sch")
        )
        if inst.sheet_path_uuids:
            sheet_file_by_uuid_path[inst.sheet_path_uuids] = filename
        if inst.sheet_path:
            sheet_file_by_uuid_path[inst.sheet_path] = filename

    by_ref: dict[str, set[str]] = defaultdict(set)
    for comp in netlist.components:
        sheet = sheet_file_by_uuid_path.get(comp.sheet_path_uuids) or sheet_file_by_uuid_path.get(
            comp.sheet_path_names
        )
        if sheet:
            by_ref[comp.reference].add(sheet)
        for occ_sheet_path, _occ_uuid in comp.source_occurrences or ():
            occ_sheet = sheet_file_by_uuid_path.get(occ_sheet_path)
            if occ_sheet:
                by_ref[comp.reference].add(occ_sheet)
    return {ref: sorted(sheets) for ref, sheets in by_ref.items()}


def extract_design_components(
    design: KiCadDesign,
    netlist: KiCadNetlist,
    *,
    variant: str | None = None,
) -> tuple[str | None, list[str], list[dict[str, Any]]]:
    """Extract clean, variant-resolved component rows sorted naturally by designator.

    Returns ``(effective_variant, available_variants, components)``.
    """
    from kicad_monkey import VariantCatalog, assemble

    catalog = VariantCatalog.discover(
        project=design.project,
        schematic=design.top_schematic,
        pcb=design.pcb,
        warn_on_inconsistency=False,
    )
    available_variants = list(catalog.names)
    effective_variant: str | None = None
    if variant:
        for name in available_variants:
            if name.casefold() == variant.strip().casefold():
                effective_variant = name
                break
        if effective_variant is None:
            effective_variant = variant.strip()

    assembled_by_ref: dict[str, Any] = {}
    if design.top_schematic is not None:
        for item in assemble(design.top_schematic, design.pcb, effective_variant):
            assembled_by_ref[item.reference] = item

    sheets_by_ref = _component_sheets_by_ref(design, netlist)
    rows: list[dict[str, Any]] = []
    seen_refs: set[str] = set()

    for comp in netlist.components:
        ref = str(comp.reference or "").strip()
        if not ref or ref.startswith("#"):
            continue
        seen_refs.add(ref)
        assembled = assembled_by_ref.get(ref)

        params: dict[str, str] = {}
        for src_map in (comp.fields, comp.properties):
            for k, v in (src_map or {}).items():
                if v is not None and str(v).strip():
                    params[str(k)] = str(v).strip()

        value = str(comp.value or "").strip()
        footprint = str(comp.footprint or "").strip()
        description = str(comp.description or params.get("Description", "") or "").strip()
        fitted = not bool(comp.dnp)
        in_bom = bool(comp.in_bom)

        if assembled is not None:
            fitted = not bool(assembled.effective_dnp)
            in_bom = bool(assembled.effective_in_bom)
            sym = assembled.symbol
            fp = assembled.footprint
            for src in (getattr(fp, "fields", None), getattr(sym, "fields", None)):
                if isinstance(src, Mapping):
                    for k, v in src.items():
                        if v is not None and str(v).strip():
                            params[str(k)] = str(v).strip()
            if sym is not None and getattr(sym, "value", ""):
                value = str(sym.value).strip()
            if params.get("Footprint"):
                footprint = params["Footprint"]
            if params.get("Description"):
                description = params["Description"]

        rows.append(
            {
                "designator": ref,
                "value": value,
                "footprint": footprint,
                "manufacturer": _lookup_alias(params, "manufacturer"),
                "mpn": _lookup_alias(params, "mpn"),
                "supplier": _lookup_alias(params, "supplier"),
                "spn": _lookup_alias(params, "supplier_part"),
                "description": description,
                "sheets": sheets_by_ref.get(ref, []),
                "fitted": fitted,
                "in_bom": in_bom,
            }
        )

    rows.sort(key=lambda r: designator_sort_key(r["designator"]))
    return effective_variant, available_variants, rows


def encode_bom_csv(components: Sequence[Mapping[str, Any]]) -> bytes:
    """Encode variant-resolved flat BOM CSV (UTF-8, naturally sorted by designator)."""
    buf = io.StringIO()
    writer = csv.writer(buf, lineterminator="\n")
    writer.writerow(BOM_COLUMNS)
    for row in components:
        if not row.get("in_bom", True):
            continue
        writer.writerow(
            [
                row["designator"],
                row["value"],
                row["footprint"],
                row["manufacturer"],
                row["mpn"],
                row["supplier"],
                row["spn"],
                row["description"],
                ", ".join(row.get("sheets", ())),
                "No" if row["fitted"] else "Yes",
            ]
        )
    return buf.getvalue().encode("utf-8")


def extract_design_nets(
    netlist: KiCadNetlist,
    components: Sequence[Mapping[str, Any]],
) -> dict[str, dict[str, Any]]:
    """Build compact human-readable netlist: net_name -> {auto_named, sheets, pin_count, pins}."""
    sheets_by_ref = {str(r["designator"]): list(r.get("sheets", ())) for r in components}
    nets_out: dict[str, dict[str, Any]] = {}
    for net in sorted(netlist.nets, key=lambda n: (n.name.casefold(), n.code)):
        net_name = str(net.name or f"Net-{net.code}")
        pins: list[str] = []
        sheets: set[str] = set()
        for term in net.terminals:
            des = str(term.designator or "").strip()
            if not des or des.startswith("#"):
                continue
            sheets.update(sheets_by_ref.get(des, ()))
            pins.append(_pin_label(des, term.pin, term.pin_name))
        pins.sort(key=lambda s: designator_sort_key(s.split(".", 1)[0]))
        key = net_name
        if key in nets_out:
            key = f"{net_name} ({net.code})"
        nets_out[key] = {
            "auto_named": bool(net.auto_named),
            "sheets": sorted(sheets),
            "pin_count": len(pins),
            "pins": pins,
        }
    return nets_out


def extract_power_rails(
    netlist: KiCadNetlist,
    components: Sequence[Mapping[str, Any]],
) -> list[dict[str, Any]]:
    """Summarize power and ground rails with pin counts, IC counts, and decoupling caps."""
    comp_by_ref = {str(r["designator"]): r for r in components}
    rails: list[dict[str, Any]] = []

    for net in netlist.nets:
        net_name = str(net.name or "").strip()
        if not net_name or is_non_power_signal_name(net_name):
            continue
        has_power_pin = False
        sheets: set[str] = set()
        ics: set[str] = set()
        caps: set[str] = set()
        pin_count = 0

        for term in net.terminals:
            des = str(term.designator or "").strip()
            if not des or des.startswith("#"):
                continue
            pin_count += 1
            ptype = str(term.pin_type or "").strip().casefold()
            if ptype in {"power_in", "power_out", "power"}:
                has_power_pin = True
            comp_row = comp_by_ref.get(des)
            if comp_row is not None:
                sheets.update(comp_row.get("sheets", ()))
                if comp_row.get("fitted", True):
                    pref = _designator_prefix(des)
                    if pref in {"U", "IC"}:
                        ics.add(des)
                    elif pref in {"C", "CP", "CT", "CE"}:
                        caps.add(des)

        if not has_power_pin and (net.auto_named or not is_power_net_name(net_name)):
            continue
        sorted_caps = sorted(caps, key=designator_sort_key)
        rails.append(
            {
                "net": net_name,
                "pin_count": pin_count,
                "ic_count": len(ics),
                "decoupling_cap_count": len(sorted_caps),
                "decoupling_caps": sorted_caps,
                "sheets": sorted(sheets),
            }
        )

    rails.sort(key=lambda r: (-int(r["pin_count"]), str(r["net"]).casefold()))
    return rails


def extract_design_erc_hints(
    design: KiCadDesign,
    netlist: KiCadNetlist,
    components: Sequence[Mapping[str, Any]],
) -> dict[str, Any]:
    """Derive lightweight electrical review hints matching ``acr dr``."""
    comp_by_ref = {str(r["designator"]): r for r in components}
    connected_pins_by_ref: dict[str, set[str]] = defaultdict(set)

    single_pin_nets: list[dict[str, Any]] = []
    multi_output_nets: list[dict[str, Any]] = []
    undriven_input_nets: list[dict[str, Any]] = []

    for net in sorted(netlist.nets, key=lambda n: (n.name.casefold(), n.code)):
        net_name = str(net.name or f"Net-{net.code}")
        fitted_pins: list[tuple[str, str]] = []
        for term in net.terminals:
            des = str(term.designator or "").strip()
            if not des or des.startswith("#"):
                continue
            connected_pins_by_ref[des].add(str(term.pin).strip())
            comp_row = comp_by_ref.get(des)
            if comp_row is not None and not comp_row.get("fitted", True):
                continue
            label = _pin_label(des, term.pin, term.pin_name)
            etype = str(term.pin_type or "unspecified").strip() or "unspecified"
            fitted_pins.append((label, etype))

        if len(fitted_pins) == 1 and not net.auto_named:
            single_pin_nets.append(
                {
                    "net": net_name,
                    "pin": fitted_pins[0][0],
                    "electrical_type": fitted_pins[0][1],
                }
            )
        if len(fitted_pins) >= 2:
            outputs = [lbl for lbl, et in fitted_pins if et.casefold() == "output"]
            if len(outputs) >= 2:
                multi_output_nets.append({"net": net_name, "outputs": outputs})
            etypes_low = {et.casefold() for _, et in fitted_pins}
            if (
                "input" in etypes_low
                and not (
                    etypes_low
                    & {
                        "output",
                        "bidirectional",
                        "tri_state",
                        "i/o",
                        "io",
                        "power",
                        "power_in",
                        "power_out",
                        "passive",
                        "open_collector",
                        "open_emitter",
                        "open collector",
                        "open emitter",
                        "unspecified",
                        "free",
                    }
                )
                and not is_power_net_name(net_name)
            ):
                undriven_input_nets.append(
                    {
                        "net": net_name,
                        "inputs": [lbl for lbl, _ in fitted_pins],
                    }
                )

    libpart_by_key = {
        (str(lp.lib), str(lp.part)): lp for lp in (getattr(netlist, "libparts", ()) or ())
    }
    unconnected_by_comp: dict[str, list[str]] = defaultdict(list)
    for comp in netlist.components:
        des = str(comp.reference or "").strip()
        if not des or des.startswith("#"):
            continue
        comp_row = comp_by_ref.get(des)
        if comp_row is not None and not comp_row.get("fitted", True):
            continue
        connected = connected_pins_by_ref.get(des, set())
        lp = libpart_by_key.get((str(comp.libsource_lib), str(comp.libsource_part)))
        pins_iter = getattr(lp, "pins", ()) if lp is not None else ()
        for pin in pins_iter or ():
            pin_num = str(getattr(pin, "number", "") or "").strip()
            pin_name = str(getattr(pin, "name", "") or "").strip()
            pin_type = str(getattr(pin, "pin_type", "") or "").strip().casefold()
            if not pin_num or pin_num in connected:
                continue
            if pin_type == "no_connect" or (pin_name and _NC_PIN_NAME_RE.match(pin_name)):
                continue
            label = (
                f"{pin_num}({pin_name})"
                if pin_name and pin_name != pin_num and pin_name != "~"
                else pin_num
            )
            unconnected_by_comp[des].append(label)

    unconnected_pins = [
        {"designator": des, "pins": sorted(set(pins), key=designator_sort_key)}
        for des, pins in sorted(
            unconnected_by_comp.items(), key=lambda kv: designator_sort_key(kv[0])
        )
    ]

    compiler_issues: list[dict[str, Any]] = []
    for diag_list in (design.schematic_diagnostics(), design.netlist_diagnostics()):
        for issue in diag_list or ():
            row: dict[str, Any] = {}
            for attr in ("severity", "code", "message", "summary"):
                val = getattr(issue, attr, None)
                if val is not None and str(val).strip():
                    row[attr] = str(val).strip()
            if row:
                compiler_issues.append(row)

    return {
        "counts": {
            "single_pin_nets": len(single_pin_nets),
            "unconnected_pin_components": len(unconnected_pins),
            "multi_output_nets": len(multi_output_nets),
            "undriven_input_nets": len(undriven_input_nets),
            "compiler_issues": len(compiler_issues),
        },
        "single_pin_nets": single_pin_nets,
        "unconnected_pins": unconnected_pins,
        "multi_output_nets": multi_output_nets,
        "undriven_input_nets": undriven_input_nets,
        "compiler_issues": compiler_issues,
    }


def extract_sheet_directives(
    design: KiCadDesign,
    nets: Mapping[str, Mapping[str, Any]],
) -> dict[str, Any]:
    """Summarize schematic directives: diff pairs, NoERC (no_connect), netclass flags, rule areas."""
    no_erc_by_sheet: dict[str, int] = defaultdict(int)
    netclass_flags: list[dict[str, Any]] = []
    rule_areas: list[dict[str, Any]] = []
    seen_files: set[str] = set()

    for inst in design.schematic_instances():
        sch = inst.schematic
        sheet_name = (
            Path(str(inst.source_path)).name
            if inst.source_path is not None
            else (f"{inst.sheet_name}.kicad_sch" if inst.sheet_name else "root.kicad_sch")
        )
        if sheet_name in seen_files:
            continue
        seen_files.add(sheet_name)
        nc_count = len(getattr(sch, "no_connects", ()) or ())
        if nc_count:
            no_erc_by_sheet[sheet_name] += nc_count
        for flag in getattr(sch, "netclass_flags", ()) or ():
            flag_name = str(getattr(flag, "text", "") or getattr(flag, "name", "") or "").strip()
            props = {
                str(getattr(p, "name", "") or ""): str(getattr(p, "value", "") or "")
                for p in (getattr(flag, "properties", ()) or ())
                if getattr(p, "name", "")
            }
            netclass_flags.append(
                {
                    "sheet": sheet_name,
                    "name": flag_name,
                    "properties": props,
                }
            )
        for area in getattr(sch, "rule_areas", ()) or ():
            area_name = str(getattr(area, "name", "") or "").strip()
            rule_areas.append(
                {
                    "sheet": sheet_name,
                    "name": area_name,
                }
            )

    net_names = {name.casefold(): name for name in nets}
    inferred_diff_pairs: list[dict[str, str]] = []
    seen_bases: set[str] = set()
    for name in sorted(nets, key=str.casefold):
        upper = name.upper()
        for pos_suf, neg_suf in _DIFF_PAIR_SUFFIXES:
            if upper.endswith(pos_suf) and len(name) > len(pos_suf):
                base = name[: -len(pos_suf)]
                mate = net_names.get((base + neg_suf).casefold())
                if mate and base.casefold() not in seen_bases:
                    seen_bases.add(base.casefold())
                    inferred_diff_pairs.append(
                        {"base": base, "positive": name, "negative": mate}
                    )
                break

    total_no_erc = sum(no_erc_by_sheet.values())
    return {
        "counts": {
            "inferred_diff_pairs": len(inferred_diff_pairs),
            "netclass_flags": len(netclass_flags),
            "rule_areas": len(rule_areas),
            "no_erc_markers": total_no_erc,
        },
        "differential_pairs": inferred_diff_pairs,
        "netclass_flags": netclass_flags,
        "rule_areas": rule_areas,
        "no_erc_by_sheet": dict(sorted(no_erc_by_sheet.items())),
    }


def collect_sheet_notes(sheet_name: str, schematic: object) -> list[dict[str, Any]]:
    """Collect non-empty authored text boxes (notes) and free text on one KiCad sheet."""
    items: list[dict[str, Any]] = []
    for box in getattr(schematic, "text_boxes", ()) or ():
        text = str(getattr(box, "text", "") or "").strip()
        if not text:
            continue
        entry: dict[str, Any] = {
            "sheet": sheet_name,
            "kind": "note",
            "uid": str(getattr(box, "uuid", "") or "").strip(),
            "text": text,
            "position_mm": {
                "x": round(float(getattr(box, "at_x", 0.0)), 2),
                "y": round(float(getattr(box, "at_y", 0.0)), 2),
            },
        }
        sx = float(getattr(box, "size_x", 0.0) or 0.0)
        sy = float(getattr(box, "size_y", 0.0) or 0.0)
        if sx > 0.0 or sy > 0.0:
            entry["_size_mm"] = [round(sx, 2), round(sy, 2)]
        items.append(entry)

    for txt in getattr(schematic, "texts", ()) or ():
        text = str(getattr(txt, "text", "") or "").strip()
        if not text:
            continue
        items.append(
            {
                "sheet": sheet_name,
                "kind": "free_text",
                "uid": str(getattr(txt, "uuid", "") or "").strip(),
                "text": text,
                "position_mm": {
                    "x": round(float(getattr(txt, "at_x", 0.0)), 2),
                    "y": round(float(getattr(txt, "at_y", 0.0)), 2),
                },
            }
        )
    return items


def build_consolidated_notes_payload(
    *,
    source_input: str,
    notes_by_sheet: Mapping[str, Sequence[Mapping[str, Any]]],
    note_enrichment: Mapping[str, Mapping[str, Any]] | None = None,
) -> dict[str, Any]:
    """Build consolidated ``notes.json`` grouped by schematic filename."""
    enrichment = note_enrichment or {}
    sheets_out: list[dict[str, Any]] = []
    total_notes = 0
    total_free_text = 0

    for sheet_name, raw_items in notes_by_sheet.items():
        if not raw_items:
            continue
        notes_list: list[dict[str, Any]] = []
        free_list: list[dict[str, Any]] = []
        for item in raw_items:
            enriched = dict(item)
            enriched.pop("sheet", None)
            enriched.pop("_size_mm", None)
            uid = str(enriched.get("uid") or "")
            extra = enrichment.get(uid)
            if extra:
                enriched.update(extra)
            if enriched.get("kind") == "note":
                notes_list.append(enriched)
            else:
                free_list.append(enriched)
        if not notes_list and not free_list:
            continue
        total_notes += len(notes_list)
        total_free_text += len(free_list)
        row: dict[str, Any] = {"sheet": sheet_name}
        if notes_list:
            row["notes"] = notes_list
        if free_list:
            row["free_text"] = free_list
        sheets_out.append(row)

    return {
        "schema": CONSOLIDATED_NOTES_SCHEMA,
        "input": source_input,
        "counts": {
            "sheets_with_notes": len(sheets_out),
            "notes": total_notes,
            "free_text": total_free_text,
        },
        "sheets": sheets_out,
    }


def build_design_summary_section(
    *,
    definition_id: str,
    input_name: str,
    effective_variant: str | None,
    available_variants: Sequence[str],
    components: Sequence[Mapping[str, Any]],
    nets: Mapping[str, Mapping[str, Any]],
    sheets: Sequence[Mapping[str, Any]],
    notes_payload: Mapping[str, Any],
    bom_relpath: str,
    notes_relpath: str,
    boards: Sequence[Mapping[str, Any]],
    erc_hints: Mapping[str, Any],
    power_rails: Sequence[Mapping[str, Any]],
    directives: Mapping[str, Any],
    source_documents: Sequence[Mapping[str, str]] = (),
) -> dict[str, Any]:
    """Build compact LLM-first ``review_summary.json`` aligned with ``acr dr`` D0."""
    comp_map: dict[str, dict[str, Any]] = {}
    fitted_count = 0
    dnp_count = 0
    for row in components:
        if row["fitted"]:
            fitted_count += 1
        else:
            dnp_count += 1
        key = str(row["designator"])
        entry: dict[str, Any] = {
            "value": row["value"],
            "footprint": row["footprint"],
            "fitted": bool(row["fitted"]),
            "sheets": list(row.get("sheets", ())),
        }
        if row.get("manufacturer"):
            entry["manufacturer"] = row["manufacturer"]
        if row.get("mpn"):
            entry["mpn"] = row["mpn"]
        if row.get("description"):
            entry["description"] = row["description"]
        comp_map[key] = entry

    notes_counts = notes_payload.get("counts", {})
    summary: dict[str, Any] = {
        "schema": REVIEW_SUMMARY_SCHEMA,
        "input": input_name,
        "root_kind": "design",
        "definition_id": definition_id,
        "variant": effective_variant,
        "available_variants": list(available_variants),
        "counts": {
            "sheets": len(sheets),
            "components": len(components),
            "fitted_components": fitted_count,
            "dnp_components": dnp_count,
            "nets": len(nets),
            "power_rails": len(power_rails),
            "boards": len(boards),
            "notes": int(notes_counts.get("notes", 0)) if isinstance(notes_counts, Mapping) else 0,
            "free_text": int(notes_counts.get("free_text", 0))
            if isinstance(notes_counts, Mapping)
            else 0,
        },
        "files": {
            "bom": bom_relpath,
            "notes": notes_relpath,
        },
        "sheets": list(sheets),
        "boards": list(boards),
        "notes": list(notes_payload.get("sheets", ())),
        "components": comp_map,
        "nets": dict(nets),
        "power_rails": list(power_rails),
        "erc_hints": dict(erc_hints),
        "directives": dict(directives),
    }
    if source_documents:
        summary["source_documents"] = [dict(item) for item in source_documents]
    return summary
