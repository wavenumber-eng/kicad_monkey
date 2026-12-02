"""L0 tests for KiCad v11 PNG pHYs 3-era scale migration (20260623) and image rotate/opacity SVG (20261025)."""

from __future__ import annotations

import base64
import json
import struct
import zlib

import pytest

from kicad_monkey.contracts import (
    decode_schematic_plot_document_a0,
    validate_schematic_plot_document_a0,
)
from kicad_monkey.kicad_ir_to_svg import render_ir_to_svg
from kicad_monkey.kicad_schematic import KiCadSchematic
from kicad_monkey.kicad_schematic_to_ir import schematic_to_ir


def _make_png_b64(width: int, height: int, *, ppm_x: int | None = None, ppm_y: int | None = None) -> str:
    def _chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    raw = bytearray()
    row = b"\x00" + (b"\xff\x00\x00" * width)
    for _ in range(height):
        raw.extend(row)
    idat = zlib.compress(bytes(raw))
    parts = [b"\x89PNG\r\n\x1a\n", _chunk(b"IHDR", ihdr)]
    if ppm_x is not None and ppm_y is not None:
        parts.append(_chunk(b"pHYs", struct.pack(">IIB", ppm_x, ppm_y, 1)))
    parts.append(_chunk(b"IDAT", idat))
    parts.append(_chunk(b"IEND", b""))
    return base64.b64encode(b"".join(parts)).decode("ascii")


def _schematic_with_image(
    version: int,
    png_b64: str,
    *,
    scale: float = 1.0,
    rotate: float | None = None,
    opacity: float | None = None,
) -> str:
    extra = []
    if rotate is not None:
        extra.append(f"\t\t(rotate {rotate})")
    if opacity is not None:
        extra.append(f"\t\t(opacity {opacity})")
    extra_block = ("\n" + "\n".join(extra)) if extra else ""
    return f"""(kicad_sch
\t(version {version})
\t(generator "eeschema")
\t(generator_version "10.99")
\t(uuid "00000000-0000-4000-8000-000000000100")
\t(paper "A4")
\t(lib_symbols)
\t(image
\t\t(at 50 40)
\t\t(scale {scale}){extra_block}
\t\t(uuid "00000000-0000-4000-8000-000000000101")
\t\t(data "{png_b64}")
\t)
\t(sheet_instances (path "/" (page "1")))
)
"""


def test_v11_png_phys_three_era_scale_migration_and_horizontal_ppi() -> None:
    # 200x100 PNG with ppm_x=3780 (exact 96 PPI, legacy truncated 37*2.54=94 PPI)
    # and ppm_y=7560 to verify KiCad uses horizontal PPI for both axes.
    png_b64 = _make_png_b64(200, 100, ppm_x=3780, ppm_y=7560)

    # Era 1: version <= 20230121 -> scale *= ppi / 300 (effective 300 PPI)
    ir_era1 = schematic_to_ir(KiCadSchematic.from_text(_schematic_with_image(20230121, png_b64)))
    validate_schematic_plot_document_a0(
        decode_schematic_plot_document_a0(json.dumps(ir_era1.to_dict()).encode("utf-8"))
    )
    rec1 = [r for r in ir_era1.records if r.kind == "image"][0]
    op1 = rec1.operations[0]
    assert op1.payload["scale"] == pytest.approx(96.0 / 300.0)
    assert op1.payload["width_nm"] == round(200 * 25_400_000 / 300.0)
    assert op1.payload["height_nm"] == round(100 * 25_400_000 / 300.0)

    # Era 2: 20230121 < version < 20260623 -> scale *= ppi / legacy_ppi (96 / 94)
    ir_era2 = schematic_to_ir(KiCadSchematic.from_text(_schematic_with_image(20250114, png_b64)))
    validate_schematic_plot_document_a0(
        decode_schematic_plot_document_a0(json.dumps(ir_era2.to_dict()).encode("utf-8"))
    )
    rec2 = [r for r in ir_era2.records if r.kind == "image"][0]
    op2 = rec2.operations[0]
    assert op2.payload["scale"] == pytest.approx(96.0 / 94.0)
    assert op2.payload["width_nm"] == round(200 * 25_400_000 / 94.0)
    assert op2.payload["height_nm"] == round(100 * 25_400_000 / 94.0)

    # Era 3: version >= 20260623 -> scale untouched, exact 96 PPI on both axes
    ir_era3 = schematic_to_ir(KiCadSchematic.from_text(_schematic_with_image(20260623, png_b64)))
    validate_schematic_plot_document_a0(
        decode_schematic_plot_document_a0(json.dumps(ir_era3.to_dict()).encode("utf-8"))
    )
    rec3 = [r for r in ir_era3.records if r.kind == "image"][0]
    op3 = rec3.operations[0]
    assert op3.payload["scale"] == pytest.approx(1.0)
    assert op3.payload["width_nm"] == round(200 * 25_400_000 / 96.0)
    assert op3.payload["height_nm"] == round(100 * 25_400_000 / 96.0)


def test_v11_image_rotate_and_opacity_ir_contract_and_svg() -> None:
    png_b64 = _make_png_b64(40, 20, ppm_x=3780, ppm_y=3780)
    sch = KiCadSchematic.from_text(
        _schematic_with_image(20261025, png_b64, scale=1.0, rotate=35.0, opacity=0.45)
    )
    ir = schematic_to_ir(sch)
    doc = ir.to_dict()
    validate_schematic_plot_document_a0(
        decode_schematic_plot_document_a0(json.dumps(doc).encode("utf-8"))
    )

    rec = [r for r in ir.records if r.kind == "image"][0]
    op = rec.operations[0]
    assert op.payload["rotate_deg"] == pytest.approx(35.0)
    assert op.payload["opacity"] == pytest.approx(0.45)

    svg = render_ir_to_svg(ir)
    assert 'transform="rotate(-35 ' in svg
    assert 'opacity="0.45"' in svg

    # Contract rejects out-of-range opacity
    bad_doc = ir.to_dict()
    bad_rec = [r for r in bad_doc["records"] if r["kind"] == "image"][0]
    bad_rec["operations"][0]["opacity"] = 1.5
    with pytest.raises(ValueError, match="opacity"):
        validate_schematic_plot_document_a0(
            decode_schematic_plot_document_a0(json.dumps(bad_doc).encode("utf-8"))
        )
