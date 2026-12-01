"""Compare KiCadFabView Gerber & Excellon Drill outputs against kicad-cli using gerbv rasterization.

Priority order:
  1. Manufacturable copper layers (F.Cu, B.Cu, In*.Cu), Solder Mask (F.Mask, B.Mask),
     Solder Paste (F.Paste, B.Paste), and Board Outline / Milling (Edge.Cuts).
  2. Drills & slots (PTH and NPTH Excellon drill/slot files).
  3. Silkscreen (F.Silkscreen, B.Silkscreen) as secondary comparison.

Usage:
    uv run --package kicad-monkey python cad/kicad_monkey/tests/fab_gerber_oracle.py
"""

from __future__ import annotations

import argparse
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from kicad_monkey import KiCadPcb

KICAD_CLI_CANDIDATES = (
    Path(r"C:\Program Files\KiCad\10.0\bin\kicad-cli.exe"),
    Path(r"C:\Program Files\KiCad\9.0\bin\kicad-cli.exe"),
    Path(r"C:\Program Files\KiCad\8.0\bin\kicad-cli.exe"),
)
GERBV_CANDIDATES = (
    Path(r"C:\Program Files\gerbv\bin\gerbv.exe"),
)


def _find_tool(name: str, candidates: tuple[Path, ...]) -> Path:
    found = shutil.which(name)
    if found:
        return Path(found)
    for cand in candidates:
        if cand.is_file():
            return cand
    raise FileNotFoundError(f"Required oracle tool not found: {name}")


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _read_png_gray(path: Path) -> np.ndarray:
    """Decode an 8-bit non-interlaced PNG (RGB, RGBA, or Grayscale) into a 2D uint8 luminance array."""
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"Not a PNG file: {path}")
    pos = 8
    width = height = bit_depth = color_type = 0
    idat_chunks: list[bytes] = []
    while pos < len(data):
        length, ctype = struct.unpack(">I4s", data[pos : pos + 8])
        chunk = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
            if bit_depth != 8 or interlace != 0:
                raise ValueError(f"Unsupported PNG format (depth={bit_depth}, interlace={interlace}): {path}")
        elif ctype == b"IDAT":
            idat_chunks.append(chunk)
        elif ctype == b"IEND":
            break

    bpp = {0: 1, 2: 3, 4: 2, 6: 4}.get(color_type)
    if bpp is None:
        raise ValueError(f"Unsupported PNG color_type={color_type}: {path}")
    raw = zlib.decompress(b"".join(idat_chunks))
    stride = width * bpp
    out = np.zeros((height, stride), dtype=np.uint8)
    prev = np.zeros(stride, dtype=np.int16)
    mv = memoryview(raw)
    offset = 0
    for y in range(height):
        ftype = mv[offset]
        offset += 1
        row = np.frombuffer(mv[offset : offset + stride], dtype=np.uint8).astype(np.int16)
        offset += stride
        if ftype == 0:
            recon = row
        elif ftype == 1:
            recon = row.copy()
            for i in range(bpp, stride):
                recon[i] = (recon[i] + recon[i - bpp]) & 0xFF
        elif ftype == 2:
            recon = (row + prev) & 0xFF
        elif ftype == 3:
            recon = row.copy()
            for i in range(stride):
                left = recon[i - bpp] if i >= bpp else 0
                recon[i] = (recon[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:
            recon = row.copy()
            for i in range(stride):
                a = int(recon[i - bpp]) if i >= bpp else 0
                b = int(prev[i])
                c = int(prev[i - bpp]) if i >= bpp else 0
                recon[i] = (recon[i] + _paeth(a, b, c)) & 0xFF
        else:
            raise ValueError(f"Unsupported PNG filter {ftype}")
        out[y] = recon.astype(np.uint8)
        prev = recon

    if bpp == 1:
        return out
    arr = out.reshape((height, width, bpp))
    return arr[:, :, 0]


def _dilate_1px(mask: np.ndarray) -> np.ndarray:
    """Fast 3x3 binary dilation (1-pixel tolerance for sub-pixel rounding)."""
    padded = np.pad(mask, 1, mode="constant", constant_values=False)
    acc = np.zeros_like(mask, dtype=bool)
    for dy in range(3):
        for dx in range(3):
            acc |= padded[dy : dy + mask.shape[0], dx : dx + mask.shape[1]]
    return acc


def _rasterize_gerbv(
    gerbv: Path,
    files: list[Path],
    out_png: Path,
    *,
    origin_in: tuple[float, float],
    window_in: tuple[float, float],
    dpi: int,
) -> np.ndarray:
    cmd = [
        str(gerbv),
        "-x",
        "png",
        "-D",
        str(dpi),
        f"--origin={origin_in[0]:.6f}x{origin_in[1]:.6f}",
        f"--window_inch={window_in[0]:.6f}x{window_in[1]:.6f}",
        "-B",
        "0",
        "-b",
        "#000000",
    ]
    for _ in files:
        cmd.extend(["-f", "#FFFFFF"])
    cmd.extend(["-o", str(out_png), *[str(f) for f in files]])
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0 or not out_png.is_file():
        raise RuntimeError(f"gerbv failed ({proc.returncode}): {proc.stderr.strip()}")
    return _read_png_gray(out_png) > 127


@dataclass(frozen=True)
class LayerScore:
    board: str
    layer: str
    priority: int
    ref_px: int
    cand_px: int
    iou: float
    recall_1px: float
    precision_1px: float
    note: str = ""


def _layer_priority(kicad_layer: str) -> int:
    if kicad_layer.endswith(".Cu") or kicad_layer in ("F.Mask", "B.Mask", "F.Paste", "B.Paste", "Edge.Cuts"):
        return 1
    if kicad_layer in ("DRILL_PTH", "DRILL_NPTH"):
        return 2
    return 3


def _kicad_layer_to_fab_key(pcb: KiCadPcb, kicad_layer: str) -> str:
    from kicad_monkey.kicad_pcb_layer_policy import copper_layer_stack

    if kicad_layer == "F.Cu":
        return "TOP"
    if kicad_layer == "B.Cu":
        return "BOTTOM"
    if kicad_layer == "F.Mask":
        return "TOPSOLDER"
    if kicad_layer == "B.Mask":
        return "BOTTOMSOLDER"
    if kicad_layer == "F.Paste":
        return "TOPPASTE"
    if kicad_layer == "B.Paste":
        return "BOTTOMPASTE"
    if kicad_layer in ("F.SilkS", "F.Silkscreen"):
        return "TOPOVERLAY"
    if kicad_layer in ("B.SilkS", "B.Silkscreen"):
        return "BOTTOMOVERLAY"
    if kicad_layer == "Edge.Cuts":
        return "PROFILE"
    if kicad_layer.endswith(".Cu"):
        stack = copper_layer_stack(pcb)
        if kicad_layer in stack:
            idx = stack.index(kicad_layer)
            if idx == 0:
                return "TOP"
            if idx == len(stack) - 1:
                return "BOTTOM"
            return f"MID{idx}"
    return kicad_layer


def _kicad_gerber_suffix(kicad_layer: str) -> str:
    return kicad_layer.replace(".", "_")


def _index_gerbers_by_fab_key(gerb_dir: Path) -> dict[str, list[Path]]:
    """Index Gerber files by Gerber X2 TF.FileFunction (with Protel extension fallback)."""
    by_key: dict[str, list[Path]] = {}
    protel_map = {
        ".GTL": "TOP",
        ".GBL": "BOTTOM",
        ".GTS": "TOPSOLDER",
        ".GBS": "BOTTOMSOLDER",
        ".GTP": "TOPPASTE",
        ".GBP": "BOTTOMPASTE",
        ".GTO": "TOPOVERLAY",
        ".GBO": "BOTTOMOVERLAY",
        ".GM1": "PROFILE",
        ".GM": "PROFILE",
    }
    for gbr in sorted(p for p in gerb_dir.iterdir() if p.is_file() and p.suffix.lower() != ".drl"):
        fk: str | None = None
        try:
            head = gbr.read_text(encoding="utf-8", errors="ignore")[:2048]
        except OSError:
            head = ""
        for line in head.splitlines():
            if "TF.FileFunction," not in line:
                continue
            payload = line.split("TF.FileFunction,", 1)[1].split("*", 1)[0]
            parts = [p.strip() for p in payload.split(",")]
            if not parts:
                continue
            kind = parts[0].lower()
            if kind == "copper" and len(parts) >= 3:
                side = parts[2].lower()
                if side == "top":
                    fk = "TOP"
                elif side == "bot":
                    fk = "BOTTOM"
                elif parts[1].upper().startswith("L") and parts[1][1:].isdigit():
                    idx = int(parts[1][1:]) - 1
                    fk = f"MID{idx}"
            elif kind == "soldermask" and len(parts) >= 2:
                fk = "TOPSOLDER" if parts[1].lower() == "top" else "BOTTOMSOLDER"
            elif kind == "paste" and len(parts) >= 2:
                fk = "TOPPASTE" if parts[1].lower() == "top" else "BOTTOMPASTE"
            elif kind == "legend" and len(parts) >= 2:
                fk = "TOPOVERLAY" if parts[1].lower() == "top" else "BOTTOMOVERLAY"
            elif kind == "profile":
                fk = "PROFILE"
            break
        if fk is None:
            suf = gbr.suffix.upper()
            if suf in protel_map:
                fk = protel_map[suf]
            elif suf.startswith(".G") and suf[2:].isdigit():
                fk = f"MID{int(suf[2:])}"
        if fk is not None:
            by_key.setdefault(fk, []).append(gbr)
    return by_key


def compare_board(
    pcb_path: Path,
    *,
    kicad_cli: Path,
    gerbv: Path,
    dpi: int = 300,
    include_silk: bool = True,
    engine: str = "python",
    kcr_bin: Path | None = None,
) -> list[LayerScore]:
    board_name = pcb_path.stem
    pcb = KiCadPcb.from_file(pcb_path)
    fab = pcb.fab(stem="cand")
    view = fab.view()

    # Determine bounding box from PROFILE when present (ignoring off-board mechanical
    # legends/title blocks that may sit at negative X), falling back to P1 manufacturing layers.
    min_x = float("inf")
    min_y = float("inf")
    max_x = float("-inf")
    max_y = float("-inf")
    prof = view.profile()
    if prof is not None:
        for pt in prof.outer.points:
            min_x = min(min_x, float(pt.x))
            min_y = min(min_y, float(pt.y))
            max_x = max(max_x, float(pt.x))
            max_y = max(max_y, float(pt.y))
    if not np.isfinite(min_x):
        p1_keys = [
            layer.key
            for layer in view.layers()
            if layer.role in ("conductor", "solder_mask", "paste", "profile")
        ] + ["PROFILE"]
        for key in p1_keys:
            try:
                items = view.layer(key)
            except Exception:
                continue
            for stroke in items.strokes or ():
                hw = float(stroke.shape.width) / 2.0
                for pt in stroke.shape.path.points:
                    min_x = min(min_x, float(pt.x) - hw)
                    min_y = min(min_y, float(pt.y) - hw)
                    max_x = max(max_x, float(pt.x) + hw)
                    max_y = max(max_y, float(pt.y) + hw)
            for land in items.lands or ():
                r = 5_000_000.0
                pos = getattr(land, "position", None)
                if pos is None:
                    continue
                cx, cy = float(pos.x), float(pos.y)
                min_x = min(min_x, cx - r)
                min_y = min(min_y, cy - r)
                max_x = max(max_x, cx + r)
                max_y = max(max_y, cy + r)
            for area in items.areas or ():
                outer = getattr(area.shape, "outer", None)
                if outer is not None:
                    for pt in getattr(outer, "points", ()):
                        min_x = min(min_x, float(pt.x))
                        min_y = min(min_y, float(pt.y))
                        max_x = max(max_x, float(pt.x))
                        max_y = max(max_y, float(pt.y))

    if not np.isfinite(min_x):
        return [LayerScore(board_name, "<empty>", 1, 0, 0, 1.0, 1.0, 1.0, "empty board")]

    pad_nm = 3_000_000.0
    nm_per_in = 25_400_000.0
    origin_in = ((min_x - pad_nm) / nm_per_in, (min_y - pad_nm) / nm_per_in)
    window_in = (
        max(0.25, (max_x - min_x + 2 * pad_nm) / nm_per_in),
        max(0.25, (max_y - min_y + 2 * pad_nm) / nm_per_in),
    )
    # Cap huge boards so rasterization stays fast and within RAM
    max_dim_px = max(window_in[0], window_in[1]) * dpi
    eff_dpi = dpi if max_dim_px <= 4000 else max(75, int(4000 / max(window_in[0], window_in[1])))

    # Discover physical layers to compare from FabView
    copper_layers = [
        layer.name for layer in view.layers() if layer.role == "conductor" and layer.name.endswith(".Cu")
    ] or ["F.Cu", "B.Cu"]
    target_layers = [
        *copper_layers,
        "F.Mask",
        "B.Mask",
        "F.Paste",
        "B.Paste",
        "Edge.Cuts",
    ]
    if include_silk:
        target_layers.extend(["F.Silkscreen", "B.Silkscreen"])

    scores: list[LayerScore] = []
    with tempfile.TemporaryDirectory(prefix="kcm_oracle_") as tmp_str:
        tmp = Path(tmp_str)
        ref_gerb_dir = tmp / "ref_gerber"
        ref_drill_dir = tmp / "ref_drill"
        cand_gerb_dir = tmp / "cand_gerber"
        cand_drill_dir = tmp / "cand_drill"
        ref_gerb_dir.mkdir()
        ref_drill_dir.mkdir()

        # 1. Run kicad-cli Gerber export (absolute coordinates, precision 6, --no-protel-ext)
        k_gerb = subprocess.run(
            [
                str(kicad_cli),
                "pcb",
                "export",
                "gerbers",
                "--no-protel-ext",
                "--precision",
                "6",
                "-l",
                ",".join(target_layers),
                "-o",
                str(ref_gerb_dir),
                str(pcb_path),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        if k_gerb.returncode != 0:
            return [LayerScore(board_name, "<kicad-cli>", 1, 0, 0, 0.0, 0.0, 0.0, k_gerb.stderr.strip()[:120])]

        # 2. Run kicad-cli Drill export (absolute, mm, decimal, route slots, separate PTH/NPTH)
        subprocess.run(
            [
                str(kicad_cli),
                "pcb",
                "export",
                "drill",
                "--format",
                "excellon",
                "--drill-origin",
                "absolute",
                "--excellon-units",
                "mm",
                "--excellon-zeros-format",
                "decimal",
                "--excellon-oval-format",
                "route",
                "--excellon-separate-th",
                "-o",
                str(ref_drill_dir),
                str(pcb_path),
            ],
            capture_output=True,
            text=True,
            check=False,
        )

        # 3. Run candidate Gerber + Drill export (Python KiCadFabView or Rust kcr fab)
        cand_by_key: dict[str, Path] = {}
        cand_pth_files: list[Path] = []
        cand_npth_files: list[Path] = []
        if engine == "rust":
            assert kcr_bin is not None, "kcr_bin is required when engine='rust'"
            cand_gerb_dir.mkdir(parents=True, exist_ok=True)
            rust_cmd = [
                str(kcr_bin),
                "fab",
                str(pcb_path),
                "-o",
                str(cand_gerb_dir),
                "--stem",
                "cand",
                "--gerbers",
                "--drill",
            ]
            if not include_silk:
                rust_cmd.append("--no-silk")
            r_proc = subprocess.run(rust_cmd, capture_output=True, text=True, check=False)
            if r_proc.returncode != 0:
                return [
                    LayerScore(
                        board_name,
                        "<rust-kcr>",
                        1,
                        0,
                        0,
                        0.0,
                        0.0,
                        0.0,
                        (r_proc.stderr or r_proc.stdout).strip()[:120],
                    )
                ]
            for fk, paths in _index_gerbers_by_fab_key(cand_gerb_dir).items():
                if paths:
                    cand_by_key[fk] = paths[0]
            cand_pth_files = sorted(
                p for p in cand_gerb_dir.glob("*.drl") if not p.name.endswith("-NPTH.drl")
            )
            cand_npth_files = sorted(cand_gerb_dir.glob("*-NPTH.drl"))
        else:
            cand_gerbers = fab.to_gerbers(
                datum="absolute",
                keepout=False,
                pad_masters=False,
                drill_guide=False,
                drill_drawing=False,
            )
            cand_gerbers.write(cand_gerb_dir, overwrite=True)
            for name, f in cand_gerbers.items():
                fp = cand_gerb_dir / name
                if not fp.is_file():
                    continue
                if f.key:
                    cand_by_key[f.key] = fp
                elif f.role == "profile":
                    cand_by_key["PROFILE"] = fp

            cand_drills = fab.to_nc_drill(datum="absolute", board_edge_rout=False)
            cand_drills.write(cand_drill_dir, overwrite=True)
            cand_pth_files = [
                cand_drill_dir / name
                for name, f in cand_drills.items()
                if f.plated is True and (cand_drill_dir / name).is_file()
            ]
            cand_npth_files = [
                cand_drill_dir / name
                for name, f in cand_drills.items()
                if f.plated is False and (cand_drill_dir / name).is_file()
            ]

        # Index reference Gerbers by Gerber X2 TF.FileFunction so user layer aliases
        # (e.g. "Top Layer", "Top Solder") match reliably.
        ref_by_fab_key = _index_gerbers_by_fab_key(ref_gerb_dir)

        # Compare each physical Gerber layer
        for klayer in target_layers:
            suf = _kicad_gerber_suffix(klayer)
            fab_key = _kicad_layer_to_fab_key(pcb, klayer)
            ref_files = ref_by_fab_key.get(fab_key) or sorted(ref_gerb_dir.glob(f"*-{suf}.gbr"))
            cand_file = cand_by_key.get(fab_key)
            if not ref_files and cand_file is None:
                continue
            ref_mask = (
                _rasterize_gerbv(gerbv, ref_files, tmp / f"ref_{suf}.png", origin_in=origin_in, window_in=window_in, dpi=eff_dpi)
                if ref_files
                else None
            )
            cand_mask = (
                _rasterize_gerbv(gerbv, [cand_file], tmp / f"cand_{suf}.png", origin_in=origin_in, window_in=window_in, dpi=eff_dpi)
                if cand_file is not None
                else None
            )
            if ref_mask is None and cand_mask is None:
                continue
            if ref_mask is None:
                ref_mask = np.zeros_like(cand_mask, dtype=bool)
            if cand_mask is None:
                cand_mask = np.zeros_like(ref_mask, dtype=bool)
            # Match shapes in case of 1px rounding difference
            h = min(ref_mask.shape[0], cand_mask.shape[0])
            w = min(ref_mask.shape[1], cand_mask.shape[1])
            ref_m = ref_mask[:h, :w]
            cand_m = cand_mask[:h, :w]
            ref_px = int(ref_m.sum())
            cand_px = int(cand_m.sum())
            if ref_px == 0 and cand_px == 0:
                continue
            inter = int((ref_m & cand_m).sum())
            union = int((ref_m | cand_m).sum())
            iou = inter / union if union else 1.0
            rec1 = int((ref_m & _dilate_1px(cand_m)).sum()) / ref_px if ref_px else 1.0
            prec1 = int((cand_m & _dilate_1px(ref_m)).sum()) / cand_px if cand_px else 1.0
            scores.append(LayerScore(board_name, klayer, _layer_priority(klayer), ref_px, cand_px, iou, rec1, prec1))

        # Compare PTH (all plated spans: through, blind, buried, micro) and NPTH Drills/Slots
        for label, is_plated in (("DRILL_PTH", True), ("DRILL_NPTH", False)):
            if is_plated:
                ref_files = sorted(
                    p for p in ref_drill_dir.glob("*.drl") if not p.name.endswith("-NPTH.drl")
                )
            else:
                ref_files = sorted(ref_drill_dir.glob("*-NPTH.drl"))
            cand_files = cand_pth_files if is_plated else cand_npth_files
            if not ref_files and not cand_files:
                continue
            ref_m = (
                _rasterize_gerbv(gerbv, ref_files, tmp / f"ref_{label}.png", origin_in=origin_in, window_in=window_in, dpi=eff_dpi)
                if ref_files
                else None
            )
            cand_m = (
                _rasterize_gerbv(gerbv, cand_files, tmp / f"cand_{label}.png", origin_in=origin_in, window_in=window_in, dpi=eff_dpi)
                if cand_files
                else None
            )
            if ref_m is None and cand_m is None:
                continue
            if ref_m is None:
                ref_m = np.zeros_like(cand_m, dtype=bool)
            if cand_m is None:
                cand_m = np.zeros_like(ref_m, dtype=bool)
            h = min(ref_m.shape[0], cand_m.shape[0])
            w = min(ref_m.shape[1], cand_m.shape[1])
            ref_m = ref_m[:h, :w]
            cand_m = cand_m[:h, :w]
            ref_px = int(ref_m.sum())
            cand_px = int(cand_m.sum())
            if ref_px == 0 and cand_px == 0:
                continue
            inter = int((ref_m & cand_m).sum())
            union = int((ref_m | cand_m).sum())
            iou = inter / union if union else 1.0
            rec1 = int((ref_m & _dilate_1px(cand_m)).sum()) / ref_px if ref_px else 1.0
            prec1 = int((cand_m & _dilate_1px(ref_m)).sum()) / cand_px if cand_px else 1.0
            scores.append(LayerScore(board_name, label, 2, ref_px, cand_px, iou, rec1, prec1))

    return scores


def _discover_boards(
    *,
    suite: str,
    tier: str | None,
    feature: str | None,
    match: str | None,
    min_kicad_major: int = 7,
) -> list[Path]:
    """Discover KiCad PCB files from WN_KICAD_SYNTHETICS and WN_TEST_CORPUS manifest."""
    from kicad_monkey.testing import corpus, synthetics

    boards: list[Path] = []
    seen: set[Path] = set()
    eff_min_major: int | None = min_kicad_major if min_kicad_major > 0 else None

    def _add(p: Path | None) -> None:
        if p is None or not p.is_file():
            return
        rp = p.resolve()
        if rp in seen:
            return
        if match and match.lower() not in rp.as_posix().lower():
            return
        seen.add(rp)
        boards.append(rp)

    if suite in ("synthetics", "all"):
        for case_dir in synthetics.iter_synthetic_cases():
            for pcb in sorted((case_dir / "input").glob("*.kicad_pcb")):
                if pcb.stat().st_size >= 512:
                    _add(pcb)

    if suite in ("foundation", "all"):
        for entry in corpus.iter_kicad_pcb_cases(
            origin="synthetic",
            feature=feature,
            min_kicad_major=eff_min_major,
        ):
            _add(corpus.resolve_kicad_manifest_path(entry, "board_file"))

    if suite in ("real_world", "all"):
        eff_tier = None if tier in (None, "all") else tier
        for entry in corpus.iter_kicad_pcb_cases(
            origin="real_world",
            size_tier=eff_tier,
            feature=feature,
            min_kicad_major=eff_min_major,
        ):
            _add(corpus.resolve_kicad_manifest_path(entry, "board_file"))

    return boards


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Compare KiCadFabView Gerbers & Drills vs kicad-cli.")
    ap.add_argument("boards", nargs="*", type=Path)
    ap.add_argument(
        "--suite",
        choices=("synthetics", "foundation", "real_world", "all"),
        default="synthetics",
        help="Unified corpus suite to sweep when no explicit boards are passed.",
    )
    ap.add_argument(
        "--tier",
        choices=("fast", "standard", "stress", "all"),
        default="fast",
        help="Real-world size tier filter (used with --suite real_world or all).",
    )
    ap.add_argument(
        "--feature",
        default=None,
        help="Filter corpus boards by pcb_features flag (e.g. blind_buried_vias, microvias, custom_pads, oval_slots, teardrops).",
    )
    ap.add_argument("--match", default=None, help="Substring filter on board path.")
    ap.add_argument(
        "--min-kicad-major",
        type=int,
        default=7,
        help="Minimum KiCad major version to include from the corpus manifest (default: 7; pass 0 for legacy).",
    )
    ap.add_argument("--dpi", type=int, default=300)
    ap.add_argument("--no-silk", action="store_true")
    ap.add_argument(
        "--engine",
        choices=("python", "rust"),
        default="python",
        help="Fabrication engine to verify against kicad-cli (default: python).",
    )
    ap.add_argument(
        "--kcr-bin",
        type=Path,
        default=None,
        help="Path to native Rust kcr binary (used with --engine rust).",
    )
    args = ap.parse_args(argv)

    kicad_cli = _find_tool("kicad-cli", KICAD_CLI_CANDIDATES)
    gerbv = _find_tool("gerbv", GERBV_CANDIDATES)
    kcr_bin: Path | None = args.kcr_bin
    if args.engine == "rust" and kcr_bin is None:
        default_kcr = Path(__file__).resolve().parents[1] / "target" / "release" / "kcr.exe"
        if not default_kcr.is_file():
            default_kcr = Path(__file__).resolve().parents[1] / "target" / "release" / "kcr"
        if not default_kcr.is_file():
            raise FileNotFoundError(f"Rust kcr binary not found at {default_kcr}; pass --kcr-bin")
        kcr_bin = default_kcr

    boards = list(args.boards)
    if not boards:
        boards = _discover_boards(
            suite=args.suite,
            tier=args.tier,
            feature=args.feature,
            match=args.match,
            min_kicad_major=args.min_kicad_major,
        )
        if not boards:
            print("No boards matched selection.", file=sys.stderr)
            return 1

    print(f"{'Board':34s} {'Layer':14s} {'P':1s} {'RefPx':>8s} {'CandPx':>8s} {'IoU':>7s} {'Rec1px':>7s} {'Prec1px':>7s}")
    print("-" * 96)
    all_scores: list[LayerScore] = []
    for b in boards:
        try:
            res = compare_board(
                b,
                kicad_cli=kicad_cli,
                gerbv=gerbv,
                dpi=args.dpi,
                include_silk=not args.no_silk,
                engine=args.engine,
                kcr_bin=kcr_bin,
            )
        except Exception as exc:
            print(f"{b.stem[:34]:34s} {'ERROR':14s} 1        -        -       -       -       -  {exc}")
            continue
        all_scores.extend(res)
        for s in res:
            flag = "" if (s.recall_1px >= 0.98 and s.precision_1px >= 0.98) else "  <-- DELTA"
            print(
                f"{s.board[:34]:34s} {s.layer:14s} {s.priority:1d} {s.ref_px:8d} {s.cand_px:8d} "
                f"{s.iou:7.4f} {s.recall_1px:7.4f} {s.precision_1px:7.4f}{flag} {s.note}"
            )
    p1 = [s for s in all_scores if s.priority == 1]
    p2 = [s for s in all_scores if s.priority == 2]
    p3 = [s for s in all_scores if s.priority == 3]
    for title, bucket in (("P1 Copper/Mask/Paste/Outline", p1), ("P2 Drills/Slots", p2), ("P3 Silkscreen", p3)):
        if bucket:
            avg_rec = sum(s.recall_1px for s in bucket) / len(bucket)
            avg_prec = sum(s.precision_1px for s in bucket) / len(bucket)
            exact = sum(1 for s in bucket if s.recall_1px >= 0.98 and s.precision_1px >= 0.98)
            print(f"\n{title}: {exact}/{len(bucket)} >=98% (1px) | mean rec1={avg_rec:.4f} prec1={avg_prec:.4f}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
