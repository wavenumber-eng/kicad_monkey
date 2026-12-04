"""ThunderScope Rev 5.3: 2D Graded-Mesh Quasi-TEM Laplace Impedance Solver & 1D Telegrapher FDTD/TDR.

Slices real copper geometry (signal traces, differential pairs, coplanar GND pours,
and inner reference planes) and real dielectric stackup layers directly from
``KiCadFabView`` on the open-source 6-layer ThunderScope Rev 5.3 oscilloscope board,
solves ∇·(ε∇φ) = 0 on a non-uniform graded finite-volume mesh in pure NumPy,
cross-checks against Hammerstad-Jensen microstrip theory, and propagates a 35 ps
TDR step down a 1D Telegrapher FDTD line comparing an intact return plane against
a split-plane antipad discontinuity.
"""

from __future__ import annotations

import base64
import html
import json
import math
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path

import numpy as np
from kicad_monkey import KiCadPcb
from shapely.geometry import LineString, Polygon

HERE = Path(__file__).resolve().parent
PCB_FILE = HERE.parent / "assets" / "projects" / "thunderscope_rev5_3" / "Thunderscope_Rev5.3.kicad_pcb"
OUT_DIR = HERE / "output"

EPS0 = 8.8541878128e-12  # F/m
C0 = 299_792_458.0  # m/s
SOLDER_MASK_DK = 3.5  # Nominal LPI solder mask Dk when stackup omits mask Dk


@dataclass(frozen=True)
class StackLayer:
    name: str
    kind: str  # "copper", "dielectric", "solder_mask"
    z_bot_mm: float
    z_top_mm: float
    dk: float
    loss_tangent: float


@dataclass(frozen=True)
class CopperSpan:
    layer: str
    x_min_mm: float
    x_max_mm: float
    role: str  # "pos", "neg", "gnd"
    net: str


@dataclass(frozen=True)
class SliceGeometry:
    title: str
    subtitle: str
    signal_layer: str
    mode: str  # "single" or "diff"
    x_center_mm: float
    y_center_mm: float
    spans: tuple[CopperSpan, ...]
    trace_width_mm: float
    trace_gap_mm: float | None
    h_ref_mm: float
    dk_ref: float


@dataclass(frozen=True)
class QuasiTemResult:
    z0_ohm: float | None
    z_diff_ohm: float | None
    z_odd_ohm: float | None
    z_even_ohm: float | None
    z_cm_ohm: float | None
    eps_eff: float
    vp_m_s: float
    c_pf_per_m: float
    l_nh_per_m: float
    iterations: int
    x_mm: np.ndarray
    z_mm: np.ndarray
    phi: np.ndarray
    emag_v_per_mm: np.ndarray
    eps_grid: np.ndarray
    cond_grid: np.ndarray


def extract_stackup_z(pcb: KiCadPcb) -> tuple[list[StackLayer], dict[str, StackLayer]]:
    """Build physical z-coordinates (mm, z=0 at bottom of B.Mask) from KiCadFabView.stackup()."""
    view = pcb.fab().view()
    rows = [r for r in view.stackup().rows if r.kind in ("copper", "dielectric", "solder_mask") and r.thickness > 0]
    # FabView stackup rows run top -> bottom; accumulate z upward from bottom
    layers: list[StackLayer] = []
    z = 0.0
    for row in reversed(rows):
        t_mm = float(row.thickness) / 1_000_000.0
        diel = getattr(row, "dielectric", None)
        dk_val = getattr(diel, "constant", None)
        lt_val = getattr(diel, "loss_tangent", None)
        if row.kind == "solder_mask":
            dk = float(dk_val) if isinstance(dk_val, (int, float)) else SOLDER_MASK_DK
            lt = float(lt_val) if isinstance(lt_val, (int, float)) else 0.02
        elif row.kind == "dielectric":
            dk = float(dk_val) if isinstance(dk_val, (int, float)) else 4.2
            lt = float(lt_val) if isinstance(lt_val, (int, float)) else 0.02
        else:
            dk = 1.0
            lt = 0.0
        layers.append(
            StackLayer(
                name=row.name,
                kind=row.kind,
                z_bot_mm=z,
                z_top_mm=z + t_mm,
                dk=dk,
                loss_tangent=lt,
            )
        )
        z += t_mm
    by_name = {ly.name: ly for ly in layers}
    return layers, by_name


def slice_board_copper(
    pcb: KiCadPcb,
    *,
    x_cut_mm: float,
    y_center_mm: float,
    half_span_mm: float,
    signal_layer: str,
    pos_net: str,
    neg_net: str | None = None,
    include_layers: tuple[str, ...] = ("F.Cu", "In1.Cu", "In2.Cu", "In3.Cu", "In4.Cu", "B.Cu"),
    gnd_void_on_layer: tuple[str, float, float] | None = None,
) -> list[CopperSpan]:
    """Slice real PCB segments & filled copper zones along a vertical cut x=x_cut_mm."""
    cut = LineString([(x_cut_mm, y_center_mm - half_span_mm), (x_cut_mm, y_center_mm + half_span_mm)])
    spans: list[CopperSpan] = []

    for seg in pcb.segments:
        if seg.layer not in include_layers:
            continue
        ls = LineString([(seg.start_x, seg.start_y), (seg.end_x, seg.end_y)])
        if not ls.intersects(cut):
            continue
        inter = ls.intersection(cut)
        if inter.geom_type != "Point":
            continue
        u = float(inter.y - y_center_mm)
        hw = float(seg.width) / 2.0
        net = pcb.resolve_net_name(seg.net)
        if seg.layer == signal_layer and net == pos_net:
            role = "pos"
        elif seg.layer == signal_layer and neg_net is not None and net == neg_net:
            role = "neg"
        else:
            role = "gnd"
        spans.append(CopperSpan(seg.layer, u - hw, u + hw, role, net))

    for zone in pcb.zones:
        if not zone.filled_polygons:
            continue
        net = pcb.resolve_net_name(zone.net)
        for fp in zone.filled_polygons:
            if fp.layer not in include_layers:
                continue
            pts = fp.points
            if len(pts) < 3:
                continue
            xs = [p[0] for p in pts]
            ys = [p[1] for p in pts]
            if (
                max(xs) < x_cut_mm
                or min(xs) > x_cut_mm
                or max(ys) < y_center_mm - half_span_mm
                or min(ys) > y_center_mm + half_span_mm
            ):
                continue
            inter = Polygon(pts).intersection(cut)
            if inter.is_empty:
                continue
            geoms = (
                [inter]
                if inter.geom_type == "LineString"
                else (list(inter.geoms) if inter.geom_type == "MultiLineString" else [])
            )
            for g in geoms:
                u0 = float(g.bounds[1] - y_center_mm)
                u1 = float(g.bounds[3] - y_center_mm)
                if u1 - u0 < 1e-4:
                    continue
                if gnd_void_on_layer is not None and fp.layer == gnd_void_on_layer[0]:
                    v0, v1 = gnd_void_on_layer[1], gnd_void_on_layer[2]
                    if u0 < v0:
                        spans.append(CopperSpan(fp.layer, u0, min(u1, v0), "gnd", net))
                    if u1 > v1:
                        spans.append(CopperSpan(fp.layer, max(u0, v1), u1, "gnd", net))
                else:
                    spans.append(CopperSpan(fp.layer, u0, u1, "gnd", net))

    return spans


def _build_graded_axis(
    fine_min: float,
    fine_max: float,
    domain_min: float,
    domain_max: float,
    dx_fine: float,
    stretch: float = 1.13,
) -> np.ndarray:
    """Build a 1D non-uniform cell-edge array: uniform inside [fine_min, fine_max], stretched outside."""
    n_fine = max(8, round((fine_max - fine_min) / dx_fine))
    core = np.linspace(fine_min, fine_max, n_fine + 1)

    left_edges: list[float] = []
    pos = fine_min
    step = dx_fine
    while pos > domain_min + 1e-9:
        step *= stretch
        pos = max(domain_min, pos - step)
        left_edges.append(pos)
    left_edges.reverse()

    right_edges: list[float] = []
    pos = fine_max
    step = dx_fine
    while pos < domain_max - 1e-9:
        step *= stretch
        pos = min(domain_max, pos + step)
        right_edges.append(pos)

    return np.concatenate([np.array(left_edges), core, np.array(right_edges)])


def _solve_laplace_fvm(
    x_edges: np.ndarray,
    z_edges: np.ndarray,
    eps_grid: np.ndarray,
    cond_grid: np.ndarray,
    phi_fixed: np.ndarray,
    max_iter: int = 2400,
    tol: float = 2e-6,
) -> tuple[np.ndarray, float, int]:
    """Conservative FVM Laplace solver using vectorized Red-Black SOR in pure NumPy.

    Returns ``(phi, charge_over_eps0, iterations)`` where ``charge_over_eps0`` is
    computed by exact Gauss's Law flux integration over a closed box enclosing
    every ``cond_grid == 1`` (+1 V) cell.
    """
    nx = len(x_edges) - 1
    nz = len(z_edges) - 1
    dx = np.diff(x_edges)[:, None]  # (nx, 1)
    dz = np.diff(z_edges)[None, :]  # (1, nz)

    # Harmonic-mean face conductances: setting eps=1e12 inside PEC conductors places
    # the Dirichlet boundary exactly on the copper surface (half-cell distance to dielectric center).
    eps_work = np.where(cond_grid != 0, 1e12, eps_grid)
    gx = (2.0 * dz) / (dx[:-1, :] / eps_work[:-1, :] + dx[1:, :] / eps_work[1:, :])
    gz = (2.0 * dx) / (dz[:, :-1] / eps_work[:, :-1] + dz[:, 1:] / eps_work[:, 1:])

    g_e = gx[1:, 1:-1]
    g_w = gx[:-1, 1:-1]
    g_n = gz[1:-1, 1:]
    g_s = gz[1:-1, :-1]
    g_sum = g_e + g_w + g_n + g_s

    fixed = cond_grid != 0
    free = ~fixed[1:-1, 1:-1]

    ii, jj = np.meshgrid(np.arange(nx - 2), np.arange(nz - 2), indexing="ij")
    red_mask = ((ii + jj) % 2 == 0) & free
    black_mask = ((ii + jj) % 2 == 1) & free

    phi = np.zeros((nx, nz), dtype=np.float64)
    phi[fixed] = phi_fixed[fixed]

    # Near-optimal SOR relaxation factor for graded 2D elliptic grid
    rho_j = 0.5 * (math.cos(math.pi / nx) + math.cos(math.pi / nz))
    omega = min(1.93, 2.0 / (1.0 + math.sqrt(max(1e-6, 1.0 - rho_j * rho_j))))

    iters = 0
    for it in range(1, max_iter + 1):
        iters = it
        rhs = (
            g_e * phi[2:, 1:-1]
            + g_w * phi[:-2, 1:-1]
            + g_n * phi[1:-1, 2:]
            + g_s * phi[1:-1, :-2]
        ) / g_sum
        delta_r = (rhs - phi[1:-1, 1:-1])[red_mask]
        phi[1:-1, 1:-1][red_mask] += omega * delta_r

        rhs = (
            g_e * phi[2:, 1:-1]
            + g_w * phi[:-2, 1:-1]
            + g_n * phi[1:-1, 2:]
            + g_s * phi[1:-1, :-2]
        ) / g_sum
        delta_b = (rhs - phi[1:-1, 1:-1])[black_mask]
        phi[1:-1, 1:-1][black_mask] += omega * delta_b

        if it % 40 == 0:
            max_res = max(float(np.max(np.abs(delta_r))), float(np.max(np.abs(delta_b))))
            if max_res < tol:
                break

    # Gauss's Law closed-contour flux integral around driven conductor faces
    def _flux_for_code(code: int) -> float:
        mask = cond_grid == code
        if not np.any(mask):
            return 0.0
        q_val = 0.0
        e_f = mask[:-1, :] & (~mask[1:, :])
        q_val += float(np.sum(gx[e_f] * (phi[:-1, :][e_f] - phi[1:, :][e_f])))
        w_f = mask[1:, :] & (~mask[:-1, :])
        q_val += float(np.sum(gx[w_f] * (phi[1:, :][w_f] - phi[:-1, :][w_f])))
        n_f = mask[:, :-1] & (~mask[:, 1:])
        q_val += float(np.sum(gz[n_f] * (phi[:, :-1][n_f] - phi[:, 1:][n_f])))
        s_f = mask[:, 1:] & (~mask[:, :-1])
        q_val += float(np.sum(gz[s_f] * (phi[:, 1:][s_f] - phi[:, :-1][s_f])))
        return q_val

    q_pos = _flux_for_code(1)
    if np.any(cond_grid == 2):
        q_neg = _flux_for_code(2)
        neg_v = float(phi_fixed[cond_grid == 2][0])
        # Symmetrize odd (+1V/-1V) or even (+1V/+1V) charge across both conductors
        q = 0.5 * (q_pos - q_neg) if neg_v < 0.0 else 0.5 * (q_pos + q_neg)
    else:
        q = q_pos

    return phi, q, iters


def solve_cross_section(
    stack_layers: list[StackLayer],
    by_name: dict[str, StackLayer],
    geom: SliceGeometry,
    *,
    include_solder_mask: bool = True,
    dx_fine_mm: float = 0.012,
    dz_fine_mm: float = 0.008,
) -> QuasiTemResult:
    """Discretize real FabView stackup + copper slice and compute Quasi-TEM Z0 / Zdiff / ε_eff / |E|."""
    sig_ly = by_name[geom.signal_layer]
    active_spans = [s for s in geom.spans if s.role in ("pos", "neg")]
    ax0 = min(s.x_min_mm for s in active_spans)
    ax1 = max(s.x_max_mm for s in active_spans)
    pad_fine_x = 0.22

    board_top = max(ly.z_top_mm for ly in stack_layers)
    # Choose vertical simulation window around active signal layer and its reference planes
    if geom.signal_layer == "F.Cu":
        z_fine_bot = by_name["In1.Cu"].z_bot_mm - 0.02
        z_fine_top = board_top + 0.08
        z_dom_bot = by_name["In2.Cu"].z_bot_mm
        z_dom_top = board_top + 1.2
    elif geom.signal_layer == "In3.Cu":
        z_fine_bot = by_name["In4.Cu"].z_bot_mm - 0.02
        z_fine_top = by_name["In3.Cu"].z_top_mm + 0.20
        z_dom_bot = by_name["B.Cu"].z_bot_mm
        z_dom_top = by_name["In2.Cu"].z_top_mm + 0.05
    else:
        z_fine_bot = 0.0
        z_fine_top = board_top
        z_dom_bot = -0.8
        z_dom_top = board_top + 0.8

    x_edges = _build_graded_axis(ax0 - pad_fine_x, ax1 + pad_fine_x, -1.5, 1.5, dx_fine_mm)
    z_edges = _build_graded_axis(z_fine_bot, z_fine_top, z_dom_bot, z_dom_top, dz_fine_mm)

    # Snap copper x-boundaries (active traces, coplanar GND, split voids) and stackup z-interfaces
    snap_x = [
        xv
        for s in geom.spans
        for xv in (s.x_min_mm, s.x_max_mm)
        if -1.5 + 1e-6 < xv < 1.5 - 1e-6
    ]
    snap_z = [
        z_val
        for ly in stack_layers
        for z_val in (ly.z_bot_mm, ly.z_top_mm)
        if z_dom_bot + 1e-6 < z_val < z_dom_top - 1e-6
    ]
    if include_solder_mask and geom.signal_layer == "F.Cu" and "F.Mask" in by_name:
        mask_t_snap = by_name["F.Mask"].z_top_mm - by_name["F.Mask"].z_bot_mm
        snap_z.extend([sig_ly.z_bot_mm + mask_t_snap, sig_ly.z_top_mm + mask_t_snap])
    x_edges = np.unique(np.concatenate([x_edges, np.array(snap_x)]))
    z_edges = np.unique(np.concatenate([z_edges, np.array(snap_z)]))
    # Remove any sliver cells < 1.5 um created by snapping
    x_edges = x_edges[np.concatenate([[True], np.diff(x_edges) >= 1.5e-3])]
    z_edges = z_edges[np.concatenate([[True], np.diff(z_edges) >= 1.5e-3])]

    xc = 0.5 * (x_edges[:-1] + x_edges[1:])
    zc = 0.5 * (z_edges[:-1] + z_edges[1:])
    nx, nz = len(xc), len(zc)

    # 1. Populate dielectric permittivity grid from FabView stackup
    eps_grid = np.ones((nx, nz), dtype=np.float64)
    diel_layers = [ly for ly in stack_layers if ly.kind == "dielectric"]
    for ly in stack_layers:
        if ly.kind == "dielectric" or (
            ly.kind == "solder_mask" and include_solder_mask and ly.name != "F.Mask"
        ):
            z_mask = (zc >= ly.z_bot_mm) & (zc <= ly.z_top_mm)
            eps_grid[:, z_mask] = ly.dk
        elif ly.kind == "copper":
            z_mask = (zc >= ly.z_bot_mm) & (zc <= ly.z_top_mm)
            if ly.name in ("F.Cu", "B.Cu"):
                eps_grid[:, z_mask] = 1.0
            else:
                # Inner copper layer resin fill: average of adjacent dielectrics
                below = [d.dk for d in diel_layers if abs(d.z_top_mm - ly.z_bot_mm) < 0.01]
                above = [d.dk for d in diel_layers if abs(d.z_bot_mm - ly.z_top_mm) < 0.01]
                adj = below + above
                eps_grid[:, z_mask] = sum(adj) / len(adj) if adj else geom.dk_ref

    # Conformal LPI solder mask on F.Cu:
    #   - Over open substrate away from copper: mask_t thick above dielectric 1 ([z_sig_bot, z_sig_bot + mask_t])
    #   - Over F.Cu copper spans: wraps conformally by mask_t laterally and vertically ([z_sig_bot, z_sig_top + mask_t])
    if include_solder_mask and geom.signal_layer == "F.Cu" and "F.Mask" in by_name:
        mask_t = by_name["F.Mask"].z_top_mm - by_name["F.Mask"].z_bot_mm
        zm_open = (zc >= sig_ly.z_bot_mm) & (zc <= sig_ly.z_bot_mm + mask_t)
        eps_grid[:, zm_open] = SOLDER_MASK_DK
        zm_cu = (zc >= sig_ly.z_bot_mm) & (zc <= sig_ly.z_top_mm + mask_t)
        for sp in geom.spans:
            if sp.layer != "F.Cu":
                continue
            xm = (xc >= sp.x_min_mm - mask_t) & (xc <= sp.x_max_mm + mask_t)
            eps_grid[np.ix_(xm, zm_cu)] = SOLDER_MASK_DK

    # 2. Populate conductor mask (0=free, 1=pos, 2=neg, 3=gnd/boundary)
    cond_grid = np.zeros((nx, nz), dtype=np.int8)
    cond_grid[0, :] = 3
    cond_grid[-1, :] = 3
    cond_grid[:, 0] = 3
    cond_grid[:, -1] = 3

    for sp in geom.spans:
        ly = by_name.get(sp.layer)
        if ly is None:
            continue
        xm = (xc >= sp.x_min_mm) & (xc <= sp.x_max_mm)
        zm = (zc >= ly.z_bot_mm) & (zc <= ly.z_top_mm)
        if not np.any(xm) or not np.any(zm):
            # Guarantee at least 1 cell in z for thin 17.5 um inner copper layers
            j_mid = int(np.argmin(np.abs(zc - 0.5 * (ly.z_bot_mm + ly.z_top_mm))))
            zm = np.zeros(nz, dtype=bool)
            zm[j_mid] = True
        code = 1 if sp.role == "pos" else (2 if sp.role == "neg" else 3)
        cond_grid[np.ix_(xm, zm)] = code

    eps_vac = np.ones_like(eps_grid)

    if geom.mode == "single":
        phi_fix = np.zeros((nx, nz), dtype=np.float64)
        phi_fix[cond_grid == 1] = 1.0
        phi, q_diel, iters = _solve_laplace_fvm(x_edges, z_edges, eps_grid, cond_grid, phi_fix)
        _, q_vac, _ = _solve_laplace_fvm(x_edges, z_edges, eps_vac, cond_grid, phi_fix)

        c_diel = EPS0 * q_diel
        c_vac = EPS0 * q_vac
        eps_eff = c_diel / c_vac
        vp = C0 / math.sqrt(eps_eff)
        z0 = 1.0 / (C0 * math.sqrt(c_diel * c_vac))
        l_per_m = 1.0 / (C0 * C0 * c_vac)

        ex, ez = np.gradient(phi, xc, zc)
        emag = np.hypot(ex, ez)
        emag[cond_grid != 0] = 0.0

        return QuasiTemResult(
            z0_ohm=z0,
            z_diff_ohm=None,
            z_odd_ohm=None,
            z_even_ohm=None,
            z_cm_ohm=None,
            eps_eff=eps_eff,
            vp_m_s=vp,
            c_pf_per_m=c_diel * 1e12,
            l_nh_per_m=l_per_m * 1e9,
            iterations=iters,
            x_mm=xc,
            z_mm=zc,
            phi=phi,
            emag_v_per_mm=emag,
            eps_grid=eps_grid,
            cond_grid=cond_grid,
        )

    # Differential pair: solve BOTH Odd mode (+1V / -1V) and Even mode (+1V / +1V)
    phi_odd_fix = np.zeros((nx, nz), dtype=np.float64)
    phi_odd_fix[cond_grid == 1] = 1.0
    phi_odd_fix[cond_grid == 2] = -1.0
    phi_odd, q_odd_diel, iters = _solve_laplace_fvm(x_edges, z_edges, eps_grid, cond_grid, phi_odd_fix)
    _, q_odd_vac, _ = _solve_laplace_fvm(x_edges, z_edges, eps_vac, cond_grid, phi_odd_fix)

    phi_even_fix = np.zeros((nx, nz), dtype=np.float64)
    phi_even_fix[cond_grid == 1] = 1.0
    phi_even_fix[cond_grid == 2] = 1.0
    _, q_even_diel, _ = _solve_laplace_fvm(x_edges, z_edges, eps_grid, cond_grid, phi_even_fix)
    _, q_even_vac, _ = _solve_laplace_fvm(x_edges, z_edges, eps_vac, cond_grid, phi_even_fix)

    c_odd = EPS0 * q_odd_diel
    c_odd_vac = EPS0 * q_odd_vac
    c_even = EPS0 * q_even_diel
    c_even_vac = EPS0 * q_even_vac

    z_odd = 1.0 / (C0 * math.sqrt(c_odd * c_odd_vac))
    z_even = 1.0 / (C0 * math.sqrt(c_even * c_even_vac))
    z_diff = 2.0 * z_odd
    z_cm = 0.5 * z_even
    eps_eff = c_odd / c_odd_vac
    vp = C0 / math.sqrt(eps_eff)
    l_odd = 1.0 / (C0 * C0 * c_odd_vac)

    ex, ez = np.gradient(phi_odd, xc, zc)
    emag = np.hypot(ex, ez)
    emag[cond_grid != 0] = 0.0

    return QuasiTemResult(
        z0_ohm=None,
        z_diff_ohm=z_diff,
        z_odd_ohm=z_odd,
        z_even_ohm=z_even,
        z_cm_ohm=z_cm,
        eps_eff=eps_eff,
        vp_m_s=vp,
        c_pf_per_m=c_odd * 1e12,
        l_nh_per_m=l_odd * 1e9,
        iterations=iters,
        x_mm=xc,
        z_mm=zc,
        phi=phi_odd,
        emag_v_per_mm=emag,
        eps_grid=eps_grid,
        cond_grid=cond_grid,
    )


def hammerstad_jensen_microstrip(w_mm: float, h_mm: float, t_mm: float, er: float) -> tuple[float, float]:
    """Closed-form Hammerstad-Jensen (1980) bare microstrip Z0 (ohms) and eps_eff with finite copper thickness."""
    def _z01(u_val: float) -> float:
        f1 = 6.0 + (2.0 * math.pi - 6.0) * math.exp(-((30.666 / u_val) ** 0.7528))
        return 59.9584916 * math.log(f1 / u_val + math.sqrt(1.0 + (2.0 / u_val) ** 2))

    u0 = w_mm / h_mm
    th = t_mm / h_mm
    du1 = (th / math.pi) * math.log(1.0 + 4.0 * math.e / (th * (1.0 / math.tanh(math.sqrt(6.517 * u0))) ** 2))
    du_r = 0.5 * du1 * (1.0 + 1.0 / math.cosh(math.sqrt(er - 1.0)))
    u1 = u0 + du1
    ur = u0 + du_r

    a = 1.0 + (1.0 / 49.0) * math.log((ur**4 + (ur / 52.0) ** 2) / (ur**4 + 0.432)) + (1.0 / 18.7) * math.log(
        1.0 + (ur / 18.1) ** 3
    )
    b = 0.564 * ((er - 0.9) / (er + 3.0)) ** 0.053
    eps_eff_0 = 0.5 * (er + 1.0) + 0.5 * (er - 1.0) * (1.0 + 10.0 / ur) ** (-a * b)

    # Hammerstad-Jensen (1980) Eq. (8)-(9): finite-thickness Z0 and eps_eff
    z01_u1 = _z01(u1)
    z01_ur = _z01(ur)
    z0 = z01_ur / math.sqrt(eps_eff_0)
    eps_eff = eps_eff_0 * (z01_u1 / z01_ur) ** 2
    return z0, eps_eff


def run_1d_telegrapher_tdr(
    z_profile_ohm: np.ndarray,
    vp_profile_m_s: np.ndarray,
    line_len_mm: float,
    *,
    z_src_ohm: float = 50.0,
    z_load_ohm: float = 50.0,
    rise_time_ps: float = 35.0,
) -> tuple[np.ndarray, np.ndarray]:
    """1D Leapfrog Yee Telegrapher FDTD simulation for TDR impedance Z_TDR(t)."""
    n_cells = len(z_profile_ohm)
    ds = (line_len_mm * 1e-3) / (n_cells - 1)
    c_arr = 1.0 / (z_profile_ohm * vp_profile_m_s)  # F/m
    l_arr = z_profile_ohm / vp_profile_m_s  # H/m
    l_half = 0.5 * (l_arr[:-1] + l_arr[1:])

    dt = 0.45 * ds / float(np.max(vp_profile_m_s))
    t_rt = 2.0 * float(np.sum(ds / vp_profile_m_s[:-1]))
    # Symmetric logistic 10%-90% rise time is 2*ln(9)*tau (~4.3944*tau)
    tau = rise_time_ps * 1e-12 / (2.0 * math.log(9.0))
    t0 = 2.0 * rise_time_ps * 1e-12
    t_total = t0 + 1.25 * t_rt + 2.5 * rise_time_ps * 1e-12
    n_steps = math.ceil(t_total / dt)

    v = np.zeros(n_cells, dtype=np.float64)
    curr = np.zeros(n_cells - 1, dtype=np.float64)

    t_out = np.zeros(n_steps, dtype=np.float64)
    v_port = np.zeros(n_steps, dtype=np.float64)

    # Half-cell semi-implicit port coefficients (Paul Ch. 8)
    alpha_src = dt / (c_arr[0] * ds * z_src_ohm)
    beta_src = 2.0 * dt / (c_arr[0] * ds)
    alpha_load = dt / (c_arr[-1] * ds * z_load_ohm)
    beta_load = 2.0 * dt / (c_arr[-1] * ds)

    for step in range(n_steps):
        t_now = step * dt
        v_src = 1.0 / (1.0 + math.exp(-(t_now - t0) / tau))  # 35 ps 10-90% logistic step (0 -> 1 V)

        # Update V at integer grid points (semi-implicit half-cell terminations at ports)
        v[0] = ((1.0 - alpha_src) * v[0] + 2.0 * alpha_src * v_src - beta_src * curr[0]) / (1.0 + alpha_src)
        v[1:-1] += (dt / (c_arr[1:-1] * ds)) * (curr[:-1] - curr[1:])
        v[-1] = ((1.0 - alpha_load) * v[-1] + beta_load * curr[-1]) / (1.0 + alpha_load)

        # Update I at half-integer grid points
        curr += (dt / (l_half * ds)) * (v[:-1] - v[1:])

        t_out[step] = (t_now - t0) * 1e12  # ps relative to 50% launch edge
        v_port[step] = v[0]

    # Convert port voltage to TDR impedance once incident edge has settled
    v_inc = 0.5 / (1.0 + np.exp(-(t_out * 1e-12) / tau))
    safe = t_out >= 0.35 * rise_time_ps
    rho = np.zeros_like(v_port)
    rho[safe] = np.clip((v_port[safe] / v_inc[safe]) - 1.0, -0.85, 0.85)
    z_tdr = z_src_ohm * (1.0 + rho) / (1.0 - rho)
    keep = t_out >= 0.0
    return t_out[keep], z_tdr[keep]


SVG_FONT = "'KiCad Stroke', ui-monospace, Consolas, monospace"


@lru_cache(maxsize=1)
def _svg_font_style_block() -> str:
    """Embed compact subsetted KiCad Stroke woff2 fonts so SVGs render natively even inside <img>."""
    fonts_dir = HERE.parent.parent / "assets" / "fonts"
    rules: list[str] = []
    for fname, weight in (
        ("kicad-stroke-svg.woff2", 400),
        ("kicad-stroke-bold-svg.woff2", 700),
    ):
        fpath = fonts_dir / fname
        if fpath.is_file():
            b64 = base64.b64encode(fpath.read_bytes()).decode("ascii")
            rules.append(
                "@font-face{"
                "font-family:'KiCad Stroke';"
                f"src:url('data:font/woff2;base64,{b64}') format('woff2');"
                f"font-weight:{weight};font-style:normal;"
                "}"
            )
    if not rules:
        return ""
    return f"<style>{''.join(rules)}</style>"


def _inferno_color(t: float, *, dark: bool) -> str:
    """High-contrast Monkey Kit heatmap ramp (Electric Blue -> Cyan -> Gold -> White on dark; Blueprint -> Orange -> Magenta -> Indigo on paper)."""
    t = max(0.0, min(1.0, t))
    if dark:
        stops = [
            (0.00, (4, 15, 32)),
            (0.25, (8, 82, 165)),
            (0.52, (0, 205, 255)),
            (0.76, (255, 198, 52)),
            (1.00, (255, 255, 224)),
        ]
    else:
        stops = [
            (0.00, (242, 248, 255)),
            (0.25, (186, 230, 253)),
            (0.52, (251, 146, 60)),
            (0.78, (219, 39, 119)),
            (1.00, (76, 29, 149)),
        ]
    for k in range(len(stops) - 1):
        t0, c0 = stops[k]
        t1, c1 = stops[k + 1]
        if t <= t1:
            u = (t - t0) / max(1e-9, t1 - t0)
            r = round(c0[0] + u * (c1[0] - c0[0]))
            g = round(c0[1] + u * (c1[1] - c0[1]))
            b = round(c0[2] + u * (c1[2] - c0[2]))
            return f"#{r:02x}{g:02x}{b:02x}"
    return "#ffffff"


def render_cross_section_svg(
    stack_layers: list[StackLayer],
    by_name: dict[str, StackLayer],
    geom: SliceGeometry,
    res: QuasiTemResult,
    *,
    dark: bool,
    ref_formula_note: str = "",
    target_ohm: float | None = None,
) -> str:
    """Render a crisp Monkey Kit vector SVG cross-section with prominent impedance callouts & KiCad Stroke font."""
    bg = "#040B13" if dark else "#F7FBFF"
    panel = "#071322" if dark else "#EBF4FC"
    fg = "#D8F4FF" if dark else "#0C2438"
    accent = "#7BD3FF" if dark else "#0277BD"
    hero_col = "#70FF86" if dark else "#047857"
    warn_col = "#FFD166" if dark else "#B45309"
    muted = "#72AECA" if dark else "#3F647E"
    border = "#0A5A82" if dark else "#94BBD6"
    cu_pos = "#FFD166" if dark else "#D97706"
    cu_neg = "#38F6FF" if dark else "#0284C7"
    cu_gnd = "#C98845" if dark else "#92400E"

    # Focused viewport around the trace(s) and immediate dielectric/reference plane
    sig_ly = by_name[geom.signal_layer]
    active_spans = [s for s in geom.spans if s.role in ("pos", "neg")]
    cx = 0.5 * (min(s.x_min_mm for s in active_spans) + max(s.x_max_mm for s in active_spans))
    x_win_min, x_win_max = cx - 0.85, cx + 0.85
    if geom.signal_layer == "F.Cu":
        z_win_min = by_name["In1.Cu"].z_bot_mm - 0.04
        z_win_max = sig_ly.z_top_mm + 0.24
    else:
        z_win_min = by_name["In4.Cu"].z_bot_mm - 0.04
        z_win_max = sig_ly.z_top_mm + 0.34

    w_px, h_px = 920.0, 500.0
    plot_x, plot_y, plot_w, plot_h = 56.0, 88.0, 824.0, 282.0

    def tx(x_mm: float) -> float:
        return plot_x + (x_mm - x_win_min) / (x_win_max - x_win_min) * plot_w

    def tz(z_mm: float) -> float:
        return plot_y + plot_h - (z_mm - z_win_min) / (z_win_max - z_win_min) * plot_h

    # Primary impedance hero value & target delta
    if geom.mode == "single" and res.z0_ohm is not None:
        hero_label = "Z₀ (SINGLE-ENDED)"
        hero_val = f"{res.z0_ohm:.2f} Ω"
        primary_num = res.z0_ohm
    else:
        assert res.z_diff_ohm is not None
        hero_label = "Z_DIFF (ODD-MODE)"
        hero_val = f"{res.z_diff_ohm:.2f} Ω"
        primary_num = res.z_diff_ohm

    delta_txt = ""
    if target_ohm is not None and target_ohm > 0:
        err_pct = ((primary_num - target_ohm) / target_ohm) * 100.0
        delta_txt = f"TARGET {target_ohm:.0f} Ω  ({err_pct:+.1f}%)"

    font_style = _svg_font_style_block()
    lines: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w_px:.0f} {h_px:.0f}" width="{w_px:.0f}" height="{h_px:.0f}">',
        f'<defs>{font_style}<clipPath id="plot-clip"><rect x="{plot_x:.1f}" y="{plot_y:.1f}" width="{plot_w:.1f}" height="{plot_h:.1f}"/></clipPath></defs>',
        f'<rect x="0" y="0" width="{w_px:.0f}" height="{h_px:.0f}" fill="{bg}"/>',
        f'<rect x="0" y="0" width="{w_px:.0f}" height="74" fill="{panel}"/>',
        f'<line x1="0" y1="74" x2="{w_px:.0f}" y2="74" stroke="{border}" stroke-width="1.2"/>',
        f'<text x="24" y="29" font-family="{SVG_FONT}" font-size="14.5" font-weight="700" fill="{accent}">{html.escape(geom.title)}</text>',
        f'<text x="24" y="53" font-family="{SVG_FONT}" font-size="10.5" fill="{muted}">{html.escape(geom.subtitle)}</text>',
    ]

    # Prominent Top-Right Hero Impedance Callout Card
    box_w, box_h = 228.0, 58.0
    box_x, box_y = w_px - box_w - 20.0, 8.0
    lines.extend(
        [
            (
                f'<rect x="{box_x:.1f}" y="{box_y:.1f}" width="{box_w:.1f}" height="{box_h:.1f}" '
                f'fill="{bg}" stroke="{hero_col}" stroke-width="1.6"/>'
            ),
            (
                f'<text x="{box_x + 12:.1f}" y="{box_y + 16:.1f}" font-family="{SVG_FONT}" '
                f'font-size="9.5" font-weight="700" fill="{muted}">{html.escape(hero_label)}</text>'
            ),
            (
                f'<text x="{box_x + 12:.1f}" y="{box_y + 42:.1f}" font-family="{SVG_FONT}" '
                f'font-size="22" font-weight="700" fill="{hero_col}">{html.escape(hero_val)}</text>'
            ),
        ]
    )
    if delta_txt:
        lines.append(
            f'<text x="{box_x + box_w - 10:.1f}" y="{box_y + 52:.1f}" text-anchor="end" '
            f'font-family="{SVG_FONT}" font-size="9.5" font-weight="700" fill="{warn_col}">{html.escape(delta_txt)}</text>'
        )

    # 1. Resampled |E| heatmap inside the plot viewport (pure crisp SVG rects)
    nx_bin, nz_bin = 84, 40
    bx = np.linspace(x_win_min, x_win_max, nx_bin + 1)
    bz = np.linspace(z_win_min, z_win_max, nz_bin + 1)
    ix = np.clip(np.searchsorted(res.x_mm, 0.5 * (bx[:-1] + bx[1:])), 0, len(res.x_mm) - 1)
    iz = np.clip(np.searchsorted(res.z_mm, 0.5 * (bz[:-1] + bz[1:])), 0, len(res.z_mm) - 1)
    e_sub = res.emag_v_per_mm[np.ix_(ix, iz)]
    e_scale = float(np.percentile(e_sub[e_sub > 0], 96)) if np.any(e_sub > 0) else 1.0

    lines.append('<g clip-path="url(#plot-clip)">')
    cell_w = plot_w / nx_bin + 0.45
    cell_h = plot_h / nz_bin + 0.45
    for i in range(nx_bin):
        px = plot_x + (i / nx_bin) * plot_w
        for j in range(nz_bin):
            val = float(e_sub[i, j])
            if val <= 0.0:
                continue
            norm = math.pow(min(1.0, val / max(1e-9, e_scale)), 0.60)
            if norm < 0.04:
                continue
            py = plot_y + plot_h - ((j + 1) / nz_bin) * plot_h
            col = _inferno_color(norm, dark=dark)
            lines.append(
                f'<rect x="{px:.1f}" y="{py:.1f}" width="{cell_w:.1f}" height="{cell_h:.1f}" '
                f'fill="{col}" fill-opacity="0.90"/>'
            )

    # 2. Stackup dielectric boundary lines & labels
    for ly in stack_layers:
        if ly.z_top_mm < z_win_min or ly.z_bot_mm > z_win_max:
            continue
        if ly.kind in ("dielectric", "solder_mask"):
            y_top = tz(ly.z_top_mm)
            y_bot = tz(ly.z_bot_mm)
            lines.append(
                f'<line x1="{plot_x:.1f}" y1="{y_top:.1f}" x2="{plot_x + plot_w:.1f}" y2="{y_top:.1f}" '
                f'stroke="{border}" stroke-width="1.0" stroke-dasharray="5 3"/>'
            )
            if y_bot - y_top > 18:
                y_mid = 0.5 * (y_top + y_bot)
                t_um = (ly.z_top_mm - ly.z_bot_mm) * 1000.0
                lines.append(
                    f'<text x="{plot_x + 10:.1f}" y="{y_mid + 4:.1f}" font-family="{SVG_FONT}" '
                    f'font-size="10.5" font-weight="700" fill="{fg}" opacity="0.92">'
                    f'{html.escape(ly.name)} ({t_um:.1f} µm, Dk={ly.dk:.2f})</text>'
                )

    # 3. Real sliced copper conductors
    for sp in geom.spans:
        ly = by_name.get(sp.layer)
        if ly is None or ly.z_top_mm < z_win_min or ly.z_bot_mm > z_win_max:
            continue
        if sp.x_max_mm < x_win_min or sp.x_min_mm > x_win_max:
            continue
        rx0, rx1 = tx(sp.x_min_mm), tx(sp.x_max_mm)
        ry0, ry1 = tz(ly.z_top_mm), tz(ly.z_bot_mm)
        fill = cu_pos if sp.role == "pos" else (cu_neg if sp.role == "neg" else cu_gnd)
        lines.append(
            f'<rect x="{rx0:.1f}" y="{ry0:.1f}" width="{max(1.8, rx1 - rx0):.1f}" '
            f'height="{max(3.5, ry1 - ry0):.1f}" fill="{fill}" stroke="{fg}" stroke-width="1.0"/>'
        )
        if sp.role in ("pos", "neg"):
            tag = "+V" if sp.role == "pos" else "−V"
            tag_col = cu_pos if sp.role == "pos" else cu_neg
            lines.append(
                f'<text x="{0.5 * (rx0 + rx1):.1f}" y="{ry0 - 8:.1f}" text-anchor="middle" '
                f'font-family="{SVG_FONT}" font-size="12" font-weight="700" fill="{tag_col}">{tag}</text>'
            )

    lines.append("</g>")
    lines.append(
        f'<rect x="{plot_x:.1f}" y="{plot_y:.1f}" width="{plot_w:.1f}" height="{plot_h:.1f}" '
        f'fill="none" stroke="{border}" stroke-width="1.4"/>'
    )

    # Axis ticks
    for tick in (-0.75, -0.5, -0.25, 0.0, 0.25, 0.5, 0.75):
        px = tx(cx + tick)
        if plot_x <= px <= plot_x + plot_w:
            lines.append(f'<line x1="{px:.1f}" y1="{plot_y + plot_h:.1f}" x2="{px:.1f}" y2="{plot_y + plot_h + 5:.1f}" stroke="{muted}"/>')
            lines.append(
                f'<text x="{px:.1f}" y="{plot_y + plot_h + 18:.1f}" text-anchor="middle" '
                f'font-family="{SVG_FONT}" font-size="10.5" fill="{muted}">{tick:+.2f} mm</text>'
            )

    # Prominent 4-Card Bottom KPI Strip
    kpi_y = plot_y + plot_h + 30.0
    kpi_h = 56.0
    gap_k = 10.0
    if geom.mode == "single" and res.z0_ohm is not None:
        cards = [
            ("CHARACTERISTIC Z₀", f"{res.z0_ohm:.2f} Ω", hero_col),
            ("EFFECTIVE ε_eff", f"{res.eps_eff:.3f}", accent),
            ("PHASE VELOCITY v_p", f"{res.vp_m_s / 1e8:.3f}×10⁸ m/s", fg),
            ("PER-LENGTH C / L", f"{res.c_pf_per_m:.1f} pF/m · {res.l_nh_per_m:.0f} nH/m", warn_col),
        ]
    else:
        assert res.z_diff_ohm is not None and res.z_odd_ohm is not None and res.z_even_ohm is not None
        cards = [
            ("DIFFERENTIAL Z_diff", f"{res.z_diff_ohm:.2f} Ω", hero_col),
            ("Z_odd / Z_even", f"{res.z_odd_ohm:.2f} / {res.z_even_ohm:.2f} Ω", accent),
            ("EFFECTIVE ε_eff", f"{res.eps_eff:.3f}", fg),
            ("PHASE VELOCITY v_p", f"{res.vp_m_s / 1e8:.3f}×10⁸ m/s", warn_col),
        ]
    card_w = (plot_w - gap_k * (len(cards) - 1)) / len(cards)
    for idx_c, (k_lbl, k_val, k_col) in enumerate(cards):
        cx0 = plot_x + idx_c * (card_w + gap_k)
        lines.extend(
            [
                (
                    f'<rect x="{cx0:.1f}" y="{kpi_y:.1f}" width="{card_w:.1f}" height="{kpi_h:.1f}" '
                    f'fill="{panel}" stroke="{border}" stroke-width="1.1"/>'
                ),
                (
                    f'<text x="{cx0 + 10:.1f}" y="{kpi_y + 18:.1f}" font-family="{SVG_FONT}" '
                    f'font-size="9.5" fill="{muted}">{html.escape(k_lbl)}</text>'
                ),
                (
                    f'<text x="{cx0 + 10:.1f}" y="{kpi_y + 42:.1f}" font-family="{SVG_FONT}" '
                    f'font-size="15.5" font-weight="700" fill="{k_col}">{html.escape(k_val)}</text>'
                ),
            ]
        )

    if ref_formula_note:
        lines.append(
            f'<text x="{plot_x:.1f}" y="{h_px - 14:.0f}" font-family="{SVG_FONT}" '
            f'font-size="10.8" fill="{muted}">{html.escape(ref_formula_note)}</text>'
        )
    lines.append("</svg>\n")
    return "\n".join(lines)


def render_tdr_svg(
    s_mm: np.ndarray,
    z_intact: np.ndarray,
    z_split: np.ndarray,
    t_ps: np.ndarray,
    tdr_intact: np.ndarray,
    tdr_split: np.ndarray,
    *,
    dark: bool,
) -> str:
    """Render side-by-side spatial Z0(s) profile and 1D FDTD TDR reflection waveform in Monkey Kit style."""
    bg = "#040B13" if dark else "#F7FBFF"
    panel = "#071322" if dark else "#EBF4FC"
    fg = "#D8F4FF" if dark else "#0C2438"
    accent = "#7BD3FF" if dark else "#0277BD"
    muted = "#72AECA" if dark else "#3F647E"
    border = "#0A5A82" if dark else "#94BBD6"
    grid = "#0A324D" if dark else "#D4E4F2"
    col_ok = "#70FF86" if dark else "#059669"
    col_bad = "#FF5A79" if dark else "#DC2626"
    warn_col = "#FFD166" if dark else "#B45309"

    # Window TDR metrics strictly inside the trace round-trip interval (excluding far-end load)
    in_trace = (t_ps >= 35.0) & (t_ps <= 225.0)
    z_ok_plateau = float(np.median(tdr_intact[in_trace]))
    z_bad_peak = float(np.max(tdr_split[in_trace]))
    dz_peak = z_bad_peak - z_ok_plateau

    w_px, h_px = 920.0, 420.0
    font_style = _svg_font_style_block()
    lines: list[str] = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w_px:.0f} {h_px:.0f}" width="{w_px:.0f}" height="{h_px:.0f}">',
        f"<defs>{font_style}</defs>",
        f'<rect x="0" y="0" width="{w_px:.0f}" height="{h_px:.0f}" fill="{bg}"/>',
        f'<rect x="0" y="0" width="{w_px:.0f}" height="72" fill="{panel}"/>',
        f'<line x1="0" y1="72" x2="{w_px:.0f}" y2="72" stroke="{border}" stroke-width="1.2"/>',
        f'<text x="24" y="29" font-family="{SVG_FONT}" font-size="14.5" font-weight="700" fill="{accent}">FE_50Z: Spatial Z₀(s) &amp; 1D FDTD TDR (35 ps Edge)</text>',
        f'<text x="24" y="52" font-family="{SVG_FONT}" font-size="10.5" fill="{muted}">Solid In1.Cu GND (green) vs. 0.90 × 2.0 mm split-plane void (red)</text>',
        f'<rect x="{w_px - 246:.1f}" y="8" width="226" height="56" fill="{bg}" stroke="{col_bad}" stroke-width="1.6"/>',
        f'<text x="{w_px - 234:.1f}" y="24" font-family="{SVG_FONT}" font-size="9.5" font-weight="700" fill="{muted}">SPLIT-VOID TDR PEAK</text>',
        f'<text x="{w_px - 234:.1f}" y="49" font-family="{SVG_FONT}" font-size="21" font-weight="700" fill="{col_bad}">{z_bad_peak:.1f} Ω</text>',
        f'<text x="{w_px - 30:.1f}" y="58" text-anchor="end" font-family="{SVG_FONT}" font-size="9.5" font-weight="700" fill="{warn_col}">ΔZ +{dz_peak:.1f} Ω vs {z_ok_plateau:.1f} Ω</text>',
    ]

    panels = [
        (60.0, 102.0, 380.0, 238.0, s_mm, z_intact, z_split, "Position along trace (mm)", "Local Z₀ (Ω)", 35.0, 105.0),
        (505.0, 102.0, 380.0, 238.0, t_ps, tdr_intact, tdr_split, "TDR round-trip time (ps)", "TDR Z(t) (Ω)", 35.0, 105.0),
    ]

    for px, py, pw, ph, x_arr, y1, y2, xlabel, ylabel, ymin, ymax in panels:
        xmin, xmax = float(x_arr[0]), float(x_arr[-1])
        x_span = max(1e-9, xmax - xmin)
        y_span = ymax - ymin

        # Grid & labels
        for ytick in (40, 50, 60, 70, 80, 90, 100):
            yy = py + ph - (max(ymin, min(ymax, float(ytick))) - ymin) / y_span * ph
            dash = "" if ytick == 50 else ' stroke-dasharray="3 3"'
            lines.append(f'<line x1="{px:.1f}" y1="{yy:.1f}" x2="{px + pw:.1f}" y2="{yy:.1f}" stroke="{grid}"{dash}/>')
            lines.append(
                f'<text x="{px - 8:.1f}" y="{yy + 4:.1f}" text-anchor="end" '
                f'font-family="{SVG_FONT}" font-size="10.5" fill="{muted}">{ytick}</text>'
            )

        pts_bad = " ".join(
            f"{px + (float(x) - xmin) / x_span * pw:.1f},"
            f"{py + ph - (max(ymin, min(ymax, float(y))) - ymin) / y_span * ph:.1f}"
            for x, y in zip(x_arr, y2, strict=True)
        )
        pts_ok = " ".join(
            f"{px + (float(x) - xmin) / x_span * pw:.1f},"
            f"{py + ph - (max(ymin, min(ymax, float(y))) - ymin) / y_span * ph:.1f}"
            for x, y in zip(x_arr, y1, strict=True)
        )
        lines.append(f'<polyline points="{pts_bad}" fill="none" stroke="{col_bad}" stroke-width="2.6"/>')
        lines.append(f'<polyline points="{pts_ok}" fill="none" stroke="{col_ok}" stroke-width="2.6"/>')
        lines.append(f'<rect x="{px:.1f}" y="{py:.1f}" width="{pw:.1f}" height="{ph:.1f}" fill="none" stroke="{border}" stroke-width="1.2"/>')
        lines.append(
            f'<text x="{px + pw / 2:.1f}" y="{py + ph + 34:.1f}" text-anchor="middle" '
            f'font-family="{SVG_FONT}" font-size="11.5" fill="{fg}">{xlabel}</text>'
        )
        lines.append(
            f'<text x="{px + 6:.1f}" y="{py - 9:.1f}" font-family="{SVG_FONT}" '
            f'font-size="12" font-weight="700" fill="{accent}">{ylabel}</text>'
        )
        for frac in (0.0, 0.25, 0.5, 0.75, 1.0):
            xv = xmin + frac * x_span
            xx = px + (xv - xmin) / x_span * pw
            lines.append(
                f'<text x="{xx:.1f}" y="{py + ph + 17:.1f}" text-anchor="middle" '
                f'font-family="{SVG_FONT}" font-size="10" fill="{muted}">{xv:.0f}</text>'
            )

    lines.append(
        f'<text x="24" y="{h_px - 14:.0f}" font-family="{SVG_FONT}" font-size="11.5" font-weight="700" fill="{fg}">'
        f'Intact Z_TDR plateau: {z_ok_plateau:.1f} Ω  ·  '
        f'Split-plane void Z_TDR peak: {z_bad_peak:.1f} Ω  (ΔZ = +{dz_peak:.1f} Ω)'
        f"</text>"
    )
    lines.append("</svg>\n")
    return "\n".join(lines)


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    pcb = KiCadPcb.from_file(PCB_FILE)
    stack_layers, by_name = extract_stackup_z(pcb)

    diel1 = by_name["dielectric 1"]
    diel4 = by_name["dielectric 4"]
    fcu = by_name["F.Cu"]
    h1_mm = diel1.z_top_mm - diel1.z_bot_mm
    h4_mm = diel4.z_top_mm - diel4.z_bot_mm
    t_fcu_mm = fcu.z_top_mm - fcu.z_bot_mm

    # 1. Single-ended 50 ohm microstrip: /CH1/BNC_IN on F.Cu (W = 0.213 mm, coplanar GND)
    fe50_spans = slice_board_copper(
        pcb,
        x_cut_mm=101.08,
        y_center_mm=72.579,
        half_span_mm=1.5,
        signal_layer="F.Cu",
        pos_net="/CH1/BNC_IN",
        include_layers=("F.Cu", "In1.Cu", "In2.Cu"),
    )
    fe50_geom = SliceGeometry(
        title="FE_50Z (/CH1/BNC_IN) — 2D Quasi-TEM Cross-Section",
        subtitle=f"F.Cu W=0.213 mm · {h1_mm * 1000:.1f} µm FR408HR (Dk={diel1.dk:.2f}) over In1.Cu + coplanar GND",
        signal_layer="F.Cu",
        mode="single",
        x_center_mm=101.08,
        y_center_mm=72.579,
        spans=tuple(fe50_spans),
        trace_width_mm=0.213,
        trace_gap_mm=None,
        h_ref_mm=h1_mm,
        dk_ref=diel1.dk,
    )
    fe50_res = solve_cross_section(stack_layers, by_name, fe50_geom, include_solder_mask=True)
    # Isolated bare microstrip (strip F.Cu coplanar GND) for apples-to-apples Hammerstad-Jensen validation
    fe50_iso_spans = tuple(sp for sp in fe50_spans if not (sp.layer == "F.Cu" and sp.role == "gnd"))
    fe50_iso_geom = SliceGeometry(
        title=fe50_geom.title,
        subtitle=fe50_geom.subtitle,
        signal_layer=fe50_geom.signal_layer,
        mode=fe50_geom.mode,
        x_center_mm=fe50_geom.x_center_mm,
        y_center_mm=fe50_geom.y_center_mm,
        spans=fe50_iso_spans,
        trace_width_mm=fe50_geom.trace_width_mm,
        trace_gap_mm=None,
        h_ref_mm=fe50_geom.h_ref_mm,
        dk_ref=fe50_geom.dk_ref,
    )
    fe50_bare = solve_cross_section(stack_layers, by_name, fe50_iso_geom, include_solder_mask=False)
    hj_z0, hj_eeff = hammerstad_jensen_microstrip(0.213, h1_mm, t_fcu_mm, diel1.dk)
    fe50_note = (
        f"Hammerstad-Jensen bare microstrip check: Z₀={hj_z0:.2f} Ω (ε_eff={hj_eeff:.3f}); "
        f"2D FVM bare={fe50_bare.z0_ohm:.2f} Ω (ε_eff={fe50_bare.eps_eff:.3f}), conformal 15.2 µm LPI mask={fe50_res.z0_ohm:.2f} Ω"
    )
    (OUT_DIR / "fe_50z_cross_section.svg").write_text(
        render_cross_section_svg(
            stack_layers, by_name, fe50_geom, fe50_res, dark=False, ref_formula_note=fe50_note, target_ohm=50.0
        ),
        encoding="utf-8",
    )
    (OUT_DIR / "fe_50z_cross_section_dark.svg").write_text(
        render_cross_section_svg(
            stack_layers, by_name, fe50_geom, fe50_res, dark=True, ref_formula_note=fe50_note, target_ohm=50.0
        ),
        encoding="utf-8",
    )

    # 2. Differential 100 ohm front-end microstrip: /ADC Driver 1/OUT_P & OUT_N on F.Cu
    fe100_spans = slice_board_copper(
        pcb,
        x_cut_mm=169.5,
        y_center_mm=87.750,
        half_span_mm=1.5,
        signal_layer="F.Cu",
        pos_net="/ADC Driver 1/OUT_P",
        neg_net="/ADC Driver 1/OUT_N",
        include_layers=("F.Cu", "In1.Cu", "In2.Cu"),
    )
    fe100_geom = SliceGeometry(
        title="FE_100Z_Diff (/ADC Driver 1/OUT_P & N) — Odd-Mode |E|",
        subtitle=f"F.Cu W=0.127 mm, S=0.130 mm · {h1_mm * 1000:.1f} µm FR408HR (Dk={diel1.dk:.2f}) + coplanar GND",
        signal_layer="F.Cu",
        mode="diff",
        x_center_mm=169.5,
        y_center_mm=87.750,
        spans=tuple(fe100_spans),
        trace_width_mm=0.127,
        trace_gap_mm=0.1302,
        h_ref_mm=h1_mm,
        dk_ref=diel1.dk,
    )
    fe100_res = solve_cross_section(stack_layers, by_name, fe100_geom, include_solder_mask=True)
    fe100_note = "Design target: 100 Ω differential (DRU FE_100Z_Diff_Outer: W=0.127 mm, S=0.13022 mm)"
    (OUT_DIR / "fe_100z_diff_cross_section.svg").write_text(
        render_cross_section_svg(
            stack_layers, by_name, fe100_geom, fe100_res, dark=False, ref_formula_note=fe100_note, target_ohm=100.0
        ),
        encoding="utf-8",
    )
    (OUT_DIR / "fe_100z_diff_cross_section_dark.svg").write_text(
        render_cross_section_svg(
            stack_layers, by_name, fe100_geom, fe100_res, dark=True, ref_formula_note=fe100_note, target_ohm=100.0
        ),
        encoding="utf-8",
    )

    # 3. Inner asymmetric stripline 85 ohm PCIe Gen3 pair: /FPGA/MGT_RX0_P & MGT_RX0_N on In3.Cu
    pcie_spans = slice_board_copper(
        pcb,
        x_cut_mm=170.3,
        y_center_mm=124.879,
        half_span_mm=1.5,
        signal_layer="In3.Cu",
        pos_net="/FPGA/MGT_RX0_P",
        neg_net="/FPGA/MGT_RX0_N",
        include_layers=("In2.Cu", "In3.Cu", "In4.Cu", "B.Cu"),
    )
    pcie_geom = SliceGeometry(
        title="PCIe Gen3 (/FPGA/MGT_RX0_P & N, In3.Cu) — Stripline",
        subtitle=f"In3.Cu W=0.148 mm, S=0.128 mm · {h4_mm * 1000:.1f} µm (Dk={diel4.dk:.2f}) to In4.Cu, 926 µm to In2.Cu",
        signal_layer="In3.Cu",
        mode="diff",
        x_center_mm=170.3,
        y_center_mm=124.879,
        spans=tuple(pcie_spans),
        trace_width_mm=0.1479,
        trace_gap_mm=0.1284,
        h_ref_mm=h4_mm,
        dk_ref=diel4.dk,
    )
    pcie_res = solve_cross_section(stack_layers, by_name, pcie_geom, include_solder_mask=True)
    pcie_note = "Design target: 85 Ω PCIe Gen3 differential (DRU PCIe_Inner: W=0.14789 mm, S=0.127 mm)"
    (OUT_DIR / "pcie_stripline_cross_section.svg").write_text(
        render_cross_section_svg(
            stack_layers, by_name, pcie_geom, pcie_res, dark=False, ref_formula_note=pcie_note, target_ohm=85.0
        ),
        encoding="utf-8",
    )
    (OUT_DIR / "pcie_stripline_cross_section_dark.svg").write_text(
        render_cross_section_svg(
            stack_layers, by_name, pcie_geom, pcie_res, dark=True, ref_formula_note=pcie_note, target_ohm=85.0
        ),
        encoding="utf-8",
    )

    # 4. Split-plane diagnostic & 1D Telegrapher FDTD TDR along a 24 mm FE_50Z channel
    fe50_split_spans = slice_board_copper(
        pcb,
        x_cut_mm=101.08,
        y_center_mm=72.579,
        half_span_mm=1.5,
        signal_layer="F.Cu",
        pos_net="/CH1/BNC_IN",
        include_layers=("F.Cu", "In1.Cu", "In2.Cu"),
        gnd_void_on_layer=("In1.Cu", -0.45, 0.45),
    )
    fe50_split_geom = SliceGeometry(
        title="FE_50Z over In1.Cu Reference-Plane Split",
        subtitle="0.90 mm antipad/split opening in In1.Cu forcing return current down to In2.Cu",
        signal_layer="F.Cu",
        mode="single",
        x_center_mm=101.08,
        y_center_mm=72.579,
        spans=tuple(fe50_split_spans),
        trace_width_mm=0.213,
        trace_gap_mm=None,
        h_ref_mm=h1_mm,
        dk_ref=diel1.dk,
    )
    fe50_split_res = solve_cross_section(stack_layers, by_name, fe50_split_geom, include_solder_mask=True)

    line_len_mm = 24.0
    n_tdr = 240
    s_mm = np.linspace(0.0, line_len_mm, n_tdr)
    assert fe50_res.z0_ohm is not None and fe50_split_res.z0_ohm is not None
    z_intact = np.full(n_tdr, fe50_res.z0_ohm, dtype=np.float64)
    vp_intact = np.full(n_tdr, fe50_res.vp_m_s, dtype=np.float64)

    z_split = z_intact.copy()
    vp_split = vp_intact.copy()
    # Place a 2.0 mm reference-plane split centered at s = 11.5 mm
    split_mask = (s_mm >= 10.5) & (s_mm <= 12.5)
    z_split[split_mask] = fe50_split_res.z0_ohm
    vp_split[split_mask] = fe50_split_res.vp_m_s

    t_ps, tdr_intact = run_1d_telegrapher_tdr(z_intact, vp_intact, line_len_mm)
    t_split_ps, tdr_split_raw = run_1d_telegrapher_tdr(z_split, vp_split, line_len_mm)
    tdr_split = np.interp(t_ps, t_split_ps, tdr_split_raw)

    (OUT_DIR / "fe_50z_tdr_profile.svg").write_text(
        render_tdr_svg(s_mm, z_intact, z_split, t_ps, tdr_intact, tdr_split, dark=False),
        encoding="utf-8",
    )
    (OUT_DIR / "fe_50z_tdr_profile_dark.svg").write_text(
        render_tdr_svg(s_mm, z_intact, z_split, t_ps, tdr_intact, tdr_split, dark=True),
        encoding="utf-8",
    )

    report = {
        "board": PCB_FILE.name,
        "physical_assumptions": [
            "2D quasi-TEM lossless electrostatic Laplace FVM (rectangular copper cross-section, zero etch trapezoid).",
            f"Nominal conformal LPI solder mask Dk={SOLDER_MASK_DK} (KiCad stackup records thickness without mask Dk).",
            "Frequency-independent static Dk (no Djordjevic-Sarkar dispersion or skin-effect surface roughness).",
            "1D Telegrapher FDTD models local Z0(s) and v_p(s) impedance discontinuities without 3D radiation.",
        ],
        "fe_50z": {
            "net": "/CH1/BNC_IN",
            "layer": "F.Cu",
            "z0_with_mask_ohm": round(fe50_res.z0_ohm, 2),
            "z0_bare_ohm": round(fe50_bare.z0_ohm or 0.0, 2),
            "hammerstad_jensen_bare_ohm": round(hj_z0, 2),
            "eps_eff": round(fe50_res.eps_eff, 3),
            "vp_m_s": round(fe50_res.vp_m_s, 1),
            "z0_over_in1_split_ohm": round(fe50_split_res.z0_ohm, 2),
        },
        "fe_100z_diff": {
            "nets": ["/ADC Driver 1/OUT_P", "/ADC Driver 1/OUT_N"],
            "layer": "F.Cu",
            "z_diff_ohm": round(fe100_res.z_diff_ohm or 0.0, 2),
            "z_odd_ohm": round(fe100_res.z_odd_ohm or 0.0, 2),
            "z_even_ohm": round(fe100_res.z_even_ohm or 0.0, 2),
            "z_cm_ohm": round(fe100_res.z_cm_ohm or 0.0, 2),
            "eps_eff": round(fe100_res.eps_eff, 3),
        },
        "pcie_stripline": {
            "nets": ["/FPGA/MGT_RX0_P", "/FPGA/MGT_RX0_N"],
            "layer": "In3.Cu",
            "z_diff_ohm": round(pcie_res.z_diff_ohm or 0.0, 2),
            "z_odd_ohm": round(pcie_res.z_odd_ohm or 0.0, 2),
            "z_even_ohm": round(pcie_res.z_even_ohm or 0.0, 2),
            "z_cm_ohm": round(pcie_res.z_cm_ohm or 0.0, 2),
            "eps_eff": round(pcie_res.eps_eff, 3),
        },
        "tdr": {
            "rise_time_ps": 35.0,
            "intact_z_tdr_ohm": round(float(np.mean(tdr_intact[(t_ps > 120) & (t_ps < 220)])), 2),
            "split_void_peak_z_tdr_ohm": round(float(np.max(tdr_split[t_ps > 90])), 2),
        },
    }
    (OUT_DIR / "thunderscope_em_report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(
        f"FE_50Z: Z0={fe50_res.z0_ohm:.2f} Ω (bare={fe50_bare.z0_ohm:.2f} Ω vs Hammerstad-Jensen={hj_z0:.2f} Ω; "
        f"over In1.Cu split={fe50_split_res.z0_ohm:.2f} Ω)"
    )
    print(
        f"FE_100Z_Diff: Z_diff={fe100_res.z_diff_ohm:.2f} Ω "
        f"(Z_odd={fe100_res.z_odd_ohm:.2f} Ω, Z_even={fe100_res.z_even_ohm:.2f} Ω)"
    )
    print(
        f"PCIe In3.Cu stripline: Z_diff={pcie_res.z_diff_ohm:.2f} Ω "
        f"(Z_odd={pcie_res.z_odd_ohm:.2f} Ω, Z_even={pcie_res.z_even_ohm:.2f} Ω)"
    )
    print(
        f"1D FDTD TDR (35 ps): intact={report['tdr']['intact_z_tdr_ohm']} Ω, "
        f"split-plane peak={report['tdr']['split_void_peak_z_tdr_ohm']} Ω"
    )


if __name__ == "__main__":
    main()
