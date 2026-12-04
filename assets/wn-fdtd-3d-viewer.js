/* Interactive 3D Copper Differential Pair Wave & Live Cross-Section (<wn-fdtd-3d-viewer>).
 * Renders the 31.8 mm ThunderScope Rev 5.3 LVDS_ADC 100 Ω differential pair
 * (/ADC/D3A_P & /ADC/D3A_N, 36 curved length-matching meander arcs, ADC U6 & FPGA U18 pads,
 * 2,342 nearby F.Cu trace & arc segments, 40 neighbor pads, 39 vias, FR408HR dielectric, and
 * In1.Cu GND plane) in Three.js, paired side-by-side with a "Looking Forward" 2D Quasi-TEM
 * cross-section panel.
 *
 * Physics: Two isolated instances of the pure-Rust WebAssembly engine:
 *   1. 160-station 1D Odd-Mode Differential Telegrapher FDTD (uniform nominal Z_diff, with
 *      optional In1.Cu split-plane void impedance step and wave reflection) mapped along the pair.
 *   2. On-click 2D Graded-Mesh Conservative FVM Laplace solver using local pair gap S(s) and
 *      asymmetric left/right neighboring F.Cu copper clearances at the selected station, with
 *      physical-millimeter RK2 electric field streamlines (-∇φ / |∇φ|).
 */

const STYLE = `
:host {
  display: block;
  margin: 1.25rem 0;
  font-family: var(--mk-body-font, 'KiCad Stroke', Consolas, monospace);
  letter-spacing: var(--mk-body-tracking, 0.015em);
}
.card {
  border: 1px solid var(--mk-border, #04496b);
  border-radius: var(--mk-radius, 0);
  background: var(--mk-panel, #040b13);
  color: var(--mk-text, #d8f4ff);
  box-shadow: var(--mk-glow, none);
  overflow: hidden;
}
.head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--mk-border, #04496b);
  background: var(--mk-panel-raised, #071322);
}
.title {
  font-family: var(--mk-heading-font, 'KiCad Stroke', monospace);
  font-size: 0.98rem;
  font-weight: 700;
  color: var(--mk-accent-bright, #7bd3ff);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.sub {
  font-size: 0.78rem;
  color: var(--mk-text-dim, #86c5e0);
  margin-top: 2px;
}
.badge {
  font-size: 0.76rem;
  padding: 3px 9px;
  border: 1px solid var(--mk-accent, #0aadff);
  background: var(--mk-bg, #02060c);
  color: var(--mk-accent-bright, #8be4ff);
}
.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  padding: 8px 14px;
  border-bottom: 1px solid var(--mk-border, #04496b);
  background: var(--mk-panel, #040b13);
}
button {
  appearance: none;
  font: inherit;
  font-size: 0.77rem;
  padding: 4px 9px;
  border: 1px solid var(--mk-border, #04496b);
  border-radius: var(--mk-radius, 0);
  background: var(--mk-panel-raised, #071322);
  color: var(--mk-text, #d8f4ff);
  cursor: pointer;
}
button:hover {
  border-color: var(--mk-accent, #0aadff);
  color: var(--mk-accent-bright, #8be4ff);
}
button.active {
  border-color: var(--mk-accent, #0aadff);
  color: #ffffff;
  background: rgba(10, 173, 255, 0.2);
  box-shadow: var(--mk-glow, none);
  font-weight: 700;
}
button.warn {
  border-color: var(--mk-warning, #ffd166);
  color: var(--mk-warning, #ffd166);
}
button.warn.active {
  border-color: #ff4d6d;
  color: #ffffff;
  background: rgba(255, 77, 109, 0.28);
}
.spacer { flex: 1 1 auto; }

.split-stage {
  display: grid;
  grid-template-columns: minmax(0, 1.68fr) minmax(320px, 1fr);
  background: #02070f;
}
@media (max-width: 920px) {
  .split-stage {
    grid-template-columns: 1fr;
  }
}

.viewport-3d {
  position: relative;
  width: 100%;
  height: 550px;
  background: radial-gradient(circle at 48% 36%, #0b1f38 0%, #030914 100%);
  cursor: crosshair;
  overflow: hidden;
}
.viewport-3d canvas {
  display: block;
  width: 100%;
  height: 100%;
}
.status {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 0.86rem;
  color: #8be4ff;
  pointer-events: none;
}
.hud {
  position: absolute;
  top: 10px;
  left: 12px;
  padding: 8px 12px;
  background: rgba(3, 10, 20, 0.90);
  border: 1px solid #0d6e9e;
  color: #e6f8ff;
  font-size: 0.74rem;
  line-height: 1.45;
  pointer-events: none;
}
.hud .z-hero-row {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin-bottom: 3px;
}
.hud .z-hero-lbl {
  font-size: 0.72rem;
  color: #8bcbe6;
  text-transform: uppercase;
  letter-spacing: 0.05em;
}
.hud .z-hero-val {
  font-size: 1.55rem;
  font-weight: 700;
  color: #70ff9c;
  line-height: 1.05;
  letter-spacing: 0.02em;
}
.hud .z-hero-val.void {
  color: #ff5c7c;
}
.hud .live-line {
  color: #ffe45e;
  font-weight: 700;
}
.hud .void-alert {
  color: #ff5c7c;
  font-weight: 700;
}
.hint {
  position: absolute;
  bottom: 10px;
  left: 50%;
  transform: translateX(-50%);
  padding: 3px 10px;
  background: rgba(3, 10, 20, 0.88);
  border: 1px solid #0d6e9e;
  color: #a5e3ff;
  font-size: 0.72rem;
  pointer-events: none;
  white-space: nowrap;
}

.panel-2d {
  display: flex;
  flex-direction: column;
  height: 550px;
  border-left: 1px solid var(--mk-border, #04496b);
  background: #040d1a;
}
@media (max-width: 920px) {
  .panel-2d {
    height: auto;
    border-left: none;
    border-top: 1px solid var(--mk-border, #04496b);
  }
}
.panel-2d-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 7px 11px;
  border-bottom: 1px solid #073854;
  background: #07182c;
  font-size: 0.74rem;
}
.panel-2d-title {
  color: #70ff9c;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.panel-2d-loc {
  color: #a8e6ff;
  font-size: 0.72rem;
}
.xs-canvas-wrap {
  position: relative;
  flex: 1 1 auto;
  min-height: 280px;
  background: #030a15;
}
.xs-canvas-wrap canvas {
  display: block;
  width: 100%;
  height: 100%;
}
.scope-wrap {
  position: relative;
  height: 128px;
  border-top: 1px solid #073854;
  background: #020812;
  cursor: ew-resize;
}
.scope-wrap canvas {
  display: block;
  width: 100%;
  height: 100%;
}
.metrics-2d {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 5px 10px;
  padding: 8px 11px;
  border-top: 1px solid #073854;
  background: #07182c;
  font-size: 0.72rem;
}
.metric-cell {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 4px;
}
.metric-cell.hero {
  grid-column: 1 / -1;
  padding-bottom: 4px;
  margin-bottom: 2px;
  border-bottom: 1px solid #0d4769;
  align-items: baseline;
}
.metric-cell.hero .metric-k {
  font-size: 0.78rem;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.05em;
}
.metric-cell.hero .metric-v {
  font-size: 1.38rem;
  line-height: 1.1;
}
.metric-k {
  color: #7cbcd8;
}
.metric-v {
  color: #ffffff;
  font-weight: 700;
}
.metric-v.gold { color: #ffe45e; }
.metric-v.cyan { color: #38f6ff; }
.metric-v.green { color: #70ff9c; }
.metric-v.red { color: #ff5c7c; }

.notice {
  padding: 8px 14px;
  border-top: 1px solid var(--mk-border, #04496b);
  border-left: 3px solid var(--mk-warning, #ffd166);
  background: var(--mk-panel-raised, #071322);
  font-size: 0.76rem;
  color: var(--mk-text-dim, #86c5e0);
  line-height: 1.5;
}
.notice strong { color: var(--mk-warning, #ffd166); }
`;

let threePromise = null;
function loadThree() {
  if (!threePromise) {
    threePromise = Promise.all([
      import("three"),
      import("three/addons/controls/OrbitControls.js"),
    ]).then(([THREE, { OrbitControls }]) => ({ THREE, OrbitControls }));
  }
  return threePromise;
}

// High-luminance vivid heatmap colormap for 2D |E(x,z,t)|
function brightHeatmapRgb(t) {
  const c = Math.max(0, Math.min(1, t));
  const stops = [
    [0.0, [4, 15, 34]],
    [0.22, [8, 72, 160]],
    [0.48, [0, 210, 255]],
    [0.72, [95, 255, 165]],
    [0.88, [255, 224, 64]],
    [1.0, [255, 255, 238]],
  ];
  for (let k = 0; k < stops.length - 1; k++) {
    const [t0, c0] = stops[k];
    const [t1, c1] = stops[k + 1];
    if (c <= t1) {
      const u = (c - t0) / Math.max(1e-9, t1 - t0);
      return [
        Math.round(c0[0] + u * (c1[0] - c0[0])),
        Math.round(c0[1] + u * (c1[1] - c0[1])),
        Math.round(c0[2] + u * (c1[2] - c0[2])),
      ];
    }
  }
  return [255, 255, 238];
}

// Smooth bilinear sample of potential phi(u, v) where u in [0, hw-1], v in [0, hh-1]
function sampleField(arr, w, h, u, v) {
  const uc = Math.max(0, Math.min(w - 1.001, u));
  const vc = Math.max(0, Math.min(h - 1.001, v));
  const i0 = Math.floor(uc);
  const j0 = Math.floor(vc);
  const fu = uc - i0;
  const fv = vc - j0;
  const a = arr[j0 * w + i0];
  const b = arr[j0 * w + i0 + 1];
  const c = arr[(j0 + 1) * w + i0];
  const d = arr[(j0 + 1) * w + i0 + 1];
  return (a * (1 - fu) + b * fu) * (1 - fv) + (c * (1 - fu) + d * fu) * fv;
}

// Trace odd-mode differential electric field streamlines (-∇φ) in physical millimeters.
// Dividing by cell-center spacing dxMm (xSpanMm / hw) and dzMm (zSpanMm / hh) avoids pixel-aspect
// distortion, and a 3.5 µm physical RK2 step keeps curves orthogonal to copper and equipotentials.
function traceDiffFieldLines(phi, emag, hw, hh, xSpanMm = 1.70, zSpanMm = 0.4514) {
  const dxMm = xSpanMm / hw;
  const dzMm = zSpanMm / hh;

  const findBox = (targetCode) => {
    let iMin = hw, iMax = 0, jMin = hh, jMax = 0;
    for (let j = 0; j < hh; j++) {
      for (let i = 0; i < hw; i++) {
        const v = emag[j * hw + i];
        if (v < 0 && Math.round(-v) === targetCode) {
          if (i < iMin) iMin = i;
          if (i > iMax) iMax = i;
          if (j < jMin) jMin = j;
          if (j > jMax) jMax = j;
        }
      }
    }
    return iMin < iMax && jMin < jMax ? { iMin, iMax, jMin, jMax } : null;
  };

  const posBox = findBox(1);
  const negBox = findBox(2);
  if (!posBox || !negBox) return [];

  // True physical gradient in V/mm: (sign * dφ/dx_mm, sign * dφ/dz_mm)
  const gradPhys = (u, v, sign) => {
    const epsU = 0.45;
    const epsV = 0.45;
    const dphidx = (sampleField(phi, hw, hh, u + epsU, v) - sampleField(phi, hw, hh, u - epsU, v)) / (2 * epsU * dxMm);
    const dphidz = (sampleField(phi, hw, hh, u, v + epsV) - sampleField(phi, hw, hh, u, v - epsV)) / (2 * epsV * dzMm);
    return [sign * dphidx, sign * dphidz];
  };

  // Fine 3.5 µm physical arc-length step (RK2 midpoint integration)
  const dsMm = 0.0035;
  const integrate = (su, sv, sign, maxSteps = 440) => {
    let u = su;
    let v = sv;
    const pts = [];
    let hitCode = 0;
    for (let step = 0; step < maxSteps; step++) {
      if (u < 1.0 || u >= hw - 2.0 || v < 1.0 || v >= hh - 2.0) break;
      const cell = emag[Math.round(v) * hw + Math.round(u)];
      if (step > 2 && cell < -0.5) {
        hitCode = Math.round(-cell);
        pts.push([u / (hw - 1) - 0.5, v / (hh - 1)]);
        break;
      }
      if (step % 2 === 0) {
        pts.push([u / (hw - 1) - 0.5, v / (hh - 1)]);
      }
      const [g1x, g1z] = gradPhys(u, v, sign);
      const m1 = Math.hypot(g1x, g1z);
      if (m1 < 1e-3) break;
      const midU = u + ((g1x / m1) * (dsMm * 0.5)) / dxMm;
      const midV = v + ((g1z / m1) * (dsMm * 0.5)) / dzMm;
      const [g2x, g2z] = gradPhys(midU, midV, sign);
      const m2 = Math.hypot(g2x, g2z);
      if (m2 < 1e-3) break;
      u += ((g2x / m2) * dsMm) / dxMm;
      v += ((g2z / m2) * dsMm) / dzMm;
    }
    return { pts, hitCode };
  };

  const lines = [];
  const pw = posBox.iMax - posBox.iMin;
  const ph = posBox.jMax - posBox.jMin;
  const posSeeds = [
    // Inner wall facing -V -> smooth gap coupling lines
    [posBox.iMax + 0.65, posBox.jMin + 0.25 * ph],
    [posBox.iMax + 0.65, posBox.jMin + 0.55 * ph],
    [posBox.iMax + 0.65, posBox.jMin + 0.82 * ph],
    // Top face -> clean arches through air/mask over to -V
    [posBox.iMin + 0.85 * pw, posBox.jMax + 0.75],
    [posBox.iMin + 0.58 * pw, posBox.jMax + 0.75],
    [posBox.iMin + 0.28 * pw, posBox.jMax + 0.75],
    // Bottom face -> downward into dielectric toward In1.Cu GND
    [posBox.iMin + 0.85 * pw, posBox.jMin - 0.75],
    [posBox.iMin + 0.58 * pw, posBox.jMin - 0.75],
    [posBox.iMin + 0.30 * pw, posBox.jMin - 0.75],
    [posBox.iMin + 0.08 * pw, posBox.jMin - 0.75],
    // Outer wall -> smooth fringing loops to coplanar Cu / In1.Cu
    [posBox.iMin - 0.65, posBox.jMin + 0.35 * ph],
    [posBox.iMin - 0.65, posBox.jMin + 0.72 * ph],
  ];

  for (const [su, sv] of posSeeds) {
    const { pts, hitCode } = integrate(su, sv, -1);
    if (pts.length >= 4) {
      lines.push({ pts, kind: hitCode === 2 ? "pair" : "gnd_pos" });
    }
  }

  const nw = negBox.iMax - negBox.iMin;
  const nh = negBox.jMax - negBox.jMin;
  const negSeeds = [
    [negBox.iMin + 0.15 * nw, negBox.jMin - 0.75],
    [negBox.iMin + 0.42 * nw, negBox.jMin - 0.75],
    [negBox.iMin + 0.70 * nw, negBox.jMin - 0.75],
    [negBox.iMin + 0.92 * nw, negBox.jMin - 0.75],
    [negBox.iMax + 0.65, negBox.jMin + 0.35 * nh],
    [negBox.iMax + 0.65, negBox.jMin + 0.72 * nh],
  ];

  for (const [su, sv] of negSeeds) {
    const { pts, hitCode } = integrate(su, sv, +1);
    if (hitCode === 1) continue;
    if (pts.length >= 4) {
      pts.reverse();
      lines.push({ pts, kind: "gnd_neg" });
    }
  }

  return lines;
}

class WnFdtd3dViewer extends HTMLElement {
  connectedCallback() {
    if (this._mounted) return;
    this._mounted = true;
    this._playing = true;
    this._splitVoid = false;
    this._exciteMode = 2; // 2 = Bipolar Diff Bit (+V / -V), 0 = Gaussian Pulse, 1 = TDR Step
    this._showSlice = true;
    this._showNeighbors = true;
    this._zScale = 2.0; // selectable 1x (true physical), 2x, or 3x vertical scale
    this._raf = null;
    this._sliceK = 112;
    this._scopeHist = new Float32Array(180);
    this._scopePtr = 0;
    this._phaseDot = 0;

    const root = this.attachShadow({ mode: "open" });
    root.innerHTML = `
      <style>${STYLE}</style>
      <div class="card">
        <div class="head">
          <div>
            <div class="title">ThunderScope LVDS_ADC (31.8 mm): 3D Wave &amp; 2D Cross-Section</div>
            <div class="sub">/ADC/D3A_P &amp; /ADC/D3A_N copper (36 meander arcs, neighboring F.Cu traces &amp; vias) · Click along the pair to move the 2D cross-section</div>
          </div>
          <div class="badge" data-badge>Loading ThunderScope LVDS…</div>
        </div>
        <div class="toolbar">
          <button type="button" data-play class="active">❚❚ Pause</button>
          <button type="button" data-reset>↺ Relaunch</button>
          <button type="button" data-mode="2" class="active">±Diff Bit</button>
          <button type="button" data-mode="0">Gaussian Pulse</button>
          <button type="button" data-mode="1">35 ps TDR Step</button>
          <button type="button" data-void class="warn">In1.Cu Split Void</button>
          <button type="button" data-zscale="1">Z: 1×</button>
          <button type="button" data-zscale="2" class="active">Z: 2×</button>
          <button type="button" data-zscale="3">Z: 3×</button>
          <button type="button" data-slice class="active">3D Cut Plane</button>
          <button type="button" data-nbr class="active">Context Cu &amp; Vias</button>
          <span class="spacer"></span>
          <button type="button" data-cam="iso">Iso</button>
          <button type="button" data-cam="meander">Meanders</button>
          <button type="button" data-cam="slice">Focus Cut</button>
          <button type="button" data-cam="top">Top</button>
        </div>
        <div class="split-stage">
          <div class="viewport-3d" data-vp3d>
            <div class="status" data-status>Loading WASM solver and ThunderScope LVDS_ADC geometry…</div>
            <div class="hud" data-hud style="display:none;"></div>
            <div class="hint">Click trace to move 3D cut plane &amp; right-hand 2D view · Drag to orbit · Scroll to zoom</div>
          </div>
          <div class="panel-2d">
            <div class="panel-2d-head">
              <span class="panel-2d-title">2D Cross-Section · Looking Forward →</span>
              <span class="panel-2d-loc" data-loc>s = 22.4 mm</span>
            </div>
            <div class="xs-canvas-wrap">
              <canvas data-xs2d></canvas>
            </div>
            <div class="scope-wrap" title="Click or drag to scrub cross-section station along all 31.8 mm">
              <canvas data-scope></canvas>
            </div>
            <div class="metrics-2d" data-metrics></div>
          </div>
        </div>
        <div class="notice">
          <strong>Reference only:</strong> 160-station 1D odd-mode Telegrapher FDTD (uniform nominal <code>Z_diff</code>, with optional <code>In1.Cu</code> split void) rendered on ThunderScope Rev 5.3 <code>/ADC/D3A_P</code> &amp; <code>/ADC/D3A_N</code> copper (<code>W = 127 µm</code>, <code>S = 130 µm</code>, <code>31.78 mm</code>). Clicking any station runs the Rust WASM 2D Laplace solver using local pair gap and asymmetric left/right neighboring copper clearances. Use <strong>Z: 1× / 2× / 3×</strong> to toggle physical thickness (111 µm FR408HR, 43 µm Cu) vs. scaled Z.
        </div>
      </div>
    `;
    this._root = root;
    this._init();
  }

  disconnectedCallback() {
    if (this._raf !== null) {
      cancelAnimationFrame(this._raf);
      this._raf = null;
    }
    if (this._ro) this._ro.disconnect();
    if (this._renderer) this._renderer.dispose();
  }

  async _init() {
    const statusEl = this._root.querySelector("[data-status]");
    const badgeEl = this._root.querySelector("[data-badge]");
    const hudEl = this._root.querySelector("[data-hud]");
    const locEl = this._root.querySelector("[data-loc]");
    const metricsEl = this._root.querySelector("[data-metrics]");
    const vp3d = this._root.querySelector("[data-vp3d]");
    const xsCanvas = this._root.querySelector("[data-xs2d]");
    const scopeCanvas = this._root.querySelector("[data-scope]");

    const wasmUrl = this.getAttribute("wasm") || "../assets/wasm/thunderscope_em_wasm.wasm";
    const lvdsUrl = this.getAttribute("lvds") || "../assets/wasm/thunderscope_lvds_3d.json";

    try {
      const [{ THREE, OrbitControls }, wasmBytes, data] = await Promise.all([
        loadThree(),
        fetch(wasmUrl).then((r) => {
          if (!r.ok) throw new Error(`WASM HTTP ${r.status}`);
          return r.arrayBuffer();
        }),
        fetch(lvdsUrl).then((r) => {
          if (!r.ok) throw new Error(`LVDS JSON HTTP ${r.status}`);
          return r.json();
        }),
      ]);

      this._THREE = THREE;
      this._data = data;

      const [waveInst, sliceInst] = await Promise.all([
        WebAssembly.instantiate(wasmBytes, {}),
        WebAssembly.instantiate(wasmBytes, {}),
      ]);
      this._waveWasm = waveInst.instance.exports;
      this._sliceWasm = sliceInst.instance.exports;

      // Board-to-3D mapping: rotate 90° CCW so ADC U6 is on Left (-X) -> FPGA U18 on Right (+X)
      const [bx0, by0, bx1, by1] = data.bounds_mm;
      const cx = 0.5 * (bx0 + bx1);
      const cy = 0.5 * (by0 + by1);
      const boardSpanX = by1 - by0;
      const boardSpanZ = bx1 - bx0;
      const toX = (by) => by - cy;
      const toZ = (bx) => -(bx - cx);
      this._map = { bx0, by0, bx1, by1, cx, cy, boardSpanX, boardSpanZ, toX, toZ };

      // Physical Z coordinates in mm (boardGroup.scale.y selects 1x, 2x, or 3x vertical scale)
      const zWinMin = 0.0791;
      const zWinMax = 0.5305;
      const zWinSpan = zWinMax - zWinMin;
      const vIn1 = (0.12785 - zWinMin) / zWinSpan;
      const yIn1 = 0.0;
      const yFcu = 0.2473 - 0.12785; // 0.11945 mm (true physical height above In1.Cu center!)
      const cuH = 0.0432;            // 43.2 µm true copper thickness
      const sliceW = 1.70;
      const sliceH = zWinSpan;       // 0.4514 mm true window height
      const yBot = yIn1 - vIn1 * sliceH;
      this._zSpec = { yIn1, yFcu, cuH, sliceW, sliceH, yBot, zWinMin, zWinMax, zWinSpan };

      this._VOID_K0 = 117;
      this._VOID_K1 = 125;

      // Precompute exact 3D station frames + real measured neighbor copper clearances
      const N = data.stations_p.length;
      this._N = N;
      const stations = [];
      for (let k = 0; k < N; k++) {
        const [pxB, pyB] = data.stations_p[k];
        const [nxB, nyB] = data.stations_n[k];
        const px = toX(pyB), pz = toZ(pxB);
        const nx = toX(nyB), nz = toZ(nxB);
        const mx = 0.5 * (px + nx), mz = 0.5 * (pz + nz);
        const cpLeft = data.cp_left_mm ? data.cp_left_mm[k] : 0.8;
        const cpRight = data.cp_right_mm ? data.cp_right_mm[k] : 0.8;
        const cpMin = data.cp_gap_mm ? data.cp_gap_mm[k] : Math.min(cpLeft, cpRight);
        stations.push({
          px, pz, nx, nz, mx, mz,
          gapMm: data.gaps_mm[k],
          cpLeft, cpRight, cpMin,
          sMm: (k / (N - 1)) * data.length_mm,
        });
      }
      for (let k = 0; k < N; k++) {
        const prev = stations[Math.max(0, k - 1)];
        const next = stations[Math.min(N - 1, k + 1)];
        let tx = next.mx - prev.mx;
        let tz = next.mz - prev.mz;
        const tl = Math.hypot(tx, tz) || 1;
        tx /= tl; tz /= tl;

        let dx = stations[k].nx - stations[k].px;
        let dz = stations[k].nz - stations[k].pz;
        const dl = Math.hypot(dx, dz) || 1;
        dx /= dl; dz /= dl;

        const rx = -tz, rz = tx;
        const pOnLeftWhenFwd = (dx * rx + dz * rz) >= 0;
        const rotY = Math.atan2(-dz, dx);

        stations[k].tx = tx;
        stations[k].tz = tz;
        stations[k].dx = dx;
        stations[k].dz = dz;
        stations[k].pOnLeftWhenFwd = pOnLeftWhenFwd;
        stations[k].rotY = rotY;
      }
      this._stations = stations;

      this._solveNominalAndVoidImpedances();
      this._configureWaveEngine();

      // Build Three.js Scene
      const scene = new THREE.Scene();
      this._scene = scene;
      // Everything sits inside _boardGroup so switching Z: 1x / 2x / 3x is instant & exact!
      const boardGroup = new THREE.Group();
      boardGroup.scale.y = this._zScale;
      this._boardGroup = boardGroup;
      scene.add(boardGroup);

      const camera = new THREE.PerspectiveCamera(36, Math.max(1, vp3d.clientWidth) / Math.max(1, vp3d.clientHeight), 0.05, 250);
      this._camera = camera;
      const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
      renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
      renderer.setSize(vp3d.clientWidth, vp3d.clientHeight);
      renderer.toneMapping = THREE.ACESFilmicToneMapping;
      renderer.toneMappingExposure = 1.25;
      vp3d.appendChild(renderer.domElement);
      this._renderer = renderer;

      const controls = new OrbitControls(camera, renderer.domElement);
      controls.enableDamping = true;
      controls.dampingFactor = 0.07;
      this._controls = controls;

      scene.add(new THREE.AmbientLight(0xd8f3ff, 1.05));
      const key = new THREE.DirectionalLight(0xffffff, 1.65);
      key.position.set(8, 16, 10);
      scene.add(key);
      const cyanRim = new THREE.DirectionalLight(0x38e8ff, 1.1);
      cyanRim.position.set(-10, 7, -8);
      scene.add(cyanRim);

      // 1. In2.Cu backup GND plane
      const in2Plane = new THREE.Mesh(
        new THREE.BoxGeometry(boardSpanX, 0.0175, boardSpanZ),
        new THREE.MeshStandardMaterial({ color: 0x5c4328, metalness: 0.72, roughness: 0.45, transparent: true, opacity: 0.65 })
      );
      in2Plane.position.set(0, yIn1 - 0.119, 0);
      boardGroup.add(in2Plane);

      // 2. In1.Cu Primary GND Reference Plane + Split-Plane Void slot
      const voidWX0 = stations[this._VOID_K0].mx - 0.08;
      const voidWX1 = stations[this._VOID_K1].mx + 0.08;
      const leftX0 = -boardSpanX * 0.5;
      const rightX1 = boardSpanX * 0.5;
      const leftW = voidWX0 - leftX0;
      const midW = voidWX1 - voidWX0;
      const rightW = rightX1 - voidWX1;

      const in1Mat = new THREE.MeshStandardMaterial({
        color: 0xc98845,
        metalness: 0.75,
        roughness: 0.34,
        transparent: true,
        opacity: 0.62,
      });
      const addIn1Slab = (w, centerX) => {
        const m = new THREE.Mesh(new THREE.BoxGeometry(w, 0.0175, boardSpanZ), in1Mat);
        m.position.set(centerX, yIn1, 0);
        boardGroup.add(m);
        return m;
      };
      addIn1Slab(leftW, leftX0 + leftW * 0.5);
      addIn1Slab(rightW, voidWX1 + rightW * 0.5);
      this._in1MidMesh = addIn1Slab(midW, 0.5 * (voidWX0 + voidWX1));

      this._voidGroup = new THREE.Group();
      const voidFrame = new THREE.LineSegments(
        new THREE.EdgesGeometry(new THREE.BoxGeometry(midW, 0.026, boardSpanZ)),
        new THREE.LineBasicMaterial({ color: 0xff3b5c })
      );
      voidFrame.position.set(0.5 * (voidWX0 + voidWX1), yIn1, 0);
      this._voidGroup.add(voidFrame);
      const voidGlow = new THREE.Mesh(
        new THREE.PlaneGeometry(midW, boardSpanZ),
        new THREE.MeshBasicMaterial({
          color: 0xff2a55,
          transparent: true,
          opacity: 0.30,
          side: THREE.DoubleSide,
          depthWrite: false,
        })
      );
      voidGlow.rotation.x = -Math.PI / 2;
      voidGlow.position.set(0.5 * (voidWX0 + voidWX1), yIn1 + 0.005, 0);
      this._voidGroup.add(voidGlow);
      this._voidGroup.visible = false;
      boardGroup.add(this._voidGroup);

      // 3. Translucent FR408HR Dielectric 1 Slab
      const dielMesh = new THREE.Mesh(
        new THREE.BoxGeometry(boardSpanX, yFcu - yIn1, boardSpanZ),
        new THREE.MeshStandardMaterial({
          color: 0x0d5c78,
          roughness: 0.65,
          metalness: 0.08,
          transparent: true,
          opacity: 0.16,
          depthWrite: false,
        })
      );
      dielMesh.position.set(0, 0.5 * (yIn1 + yFcu), 0);
      boardGroup.add(dielMesh);

      // Invisible click-pick plane at trace height
      const pickPlane = new THREE.Mesh(
        new THREE.PlaneGeometry(boardSpanX + 2, boardSpanZ + 2),
        new THREE.MeshBasicMaterial({ visible: false })
      );
      pickPlane.rotation.x = -Math.PI / 2;
      pickPlane.position.y = yFcu;
      boardGroup.add(pickPlane);

      // 4. ALL Context Neighbor F.Cu Traces, Curved Arcs, Neighbor Pads & PCB Vias!
      //    Rendered with exact segment lengths + round cylinder joint caps (matching D3A_P/D3A_N)
      //    and opaque material so overlapping translucent box seams never appear when zoomed in!
      const contextGroup = new THREE.Group();
      const nSegs = data.neighbor_segs.length;
      const nbrGeo = new THREE.BoxGeometry(1, cuH * 0.65, 1);
      const nbrCapGeo = new THREE.CylinderGeometry(0.5, 0.5, cuH * 0.65, 10);
      const nbrMat = new THREE.MeshStandardMaterial({
        color: 0x2b628c,
        emissive: 0x0a253a,
        emissiveIntensity: 0.32,
        metalness: 0.72,
        roughness: 0.36,
      });
      const nbrInst = new THREE.InstancedMesh(nbrGeo, nbrMat, nSegs);
      const dummy = new THREE.Object3D();
      const capMap = new Map();
      for (let i = 0; i < nSegs; i++) {
        const [ax, ay, bx, by, w] = data.neighbor_segs[i];
        const x1 = toX(ay), z1 = toZ(ax);
        const x2 = toX(by), z2 = toZ(bx);
        const len = Math.max(0.001, Math.hypot(x2 - x1, z2 - z1));
        dummy.position.set(0.5 * (x1 + x2), yFcu + cuH * 0.32, 0.5 * (z1 + z2));
        dummy.rotation.set(0, -Math.atan2(z2 - z1, x2 - x1), 0);
        dummy.scale.set(len, 1, w);
        dummy.updateMatrix();
        nbrInst.setMatrixAt(i, dummy.matrix);

        const k1 = `${ax.toFixed(4)},${ay.toFixed(4)}`;
        const prev1 = capMap.get(k1);
        if (!prev1 || w > prev1[2]) capMap.set(k1, [x1, z1, w]);
        const k2 = `${bx.toFixed(4)},${by.toFixed(4)}`;
        const prev2 = capMap.get(k2);
        if (!prev2 || w > prev2[2]) capMap.set(k2, [x2, z2, w]);
      }
      nbrInst.instanceMatrix.needsUpdate = true;
      contextGroup.add(nbrInst);

      const capPts = Array.from(capMap.values());
      const nbrCapInst = new THREE.InstancedMesh(nbrCapGeo, nbrMat, capPts.length);
      for (let i = 0; i < capPts.length; i++) {
        const [cxP, czP, w] = capPts[i];
        dummy.position.set(cxP, yFcu + cuH * 0.32, czP);
        dummy.rotation.set(0, 0, 0);
        dummy.scale.set(w, 1, w);
        dummy.updateMatrix();
        nbrCapInst.setMatrixAt(i, dummy.matrix);
      }
      nbrCapInst.instanceMatrix.needsUpdate = true;
      contextGroup.add(nbrCapInst);

      // Neighboring F.Cu Pads (FPGA U18 BGA array & ADC U6 QFN row)
      const nbrPadMat = new THREE.MeshStandardMaterial({
        color: 0x4da0d4,
        emissive: 0x0e3a5c,
        emissiveIntensity: 0.38,
        metalness: 0.78,
        roughness: 0.28,
        transparent: true,
        opacity: 0.80,
      });
      for (const [px, py, sx, sy, pang, shapeChar] of data.neighbor_pads || []) {
        let pm;
        if (shapeChar === "c") {
          pm = new THREE.Mesh(new THREE.CylinderGeometry(sx * 0.5, sx * 0.5, cuH * 0.85, 16), nbrPadMat);
        } else {
          // Swapped sx/sy due to 90° board rotation; honor pad rotation angle cleanly
          pm = new THREE.Mesh(new THREE.BoxGeometry(sy, cuH * 0.85, sx), nbrPadMat);
          if (Math.abs(pang) > 0.1) pm.rotation.y = (pang * Math.PI) / 180;
        }
        pm.position.set(toX(py), yFcu + cuH * 0.42, toZ(px));
        contextGroup.add(pm);
      }

      // Real PCB Vias (copper annular rings + plated barrels down through FR408HR + dark drill bore!)
      const viaCuMat = new THREE.MeshStandardMaterial({
        color: 0xd49a56,
        emissive: 0x543210,
        emissiveIntensity: 0.35,
        metalness: 0.85,
        roughness: 0.24,
      });
      const viaHoleMat = new THREE.MeshBasicMaterial({ color: 0x030912 });
      const barrelH = yFcu + cuH - (yIn1 - 0.119);
      const barrelY = 0.5 * (yFcu + cuH + (yIn1 - 0.119));
      for (const [vx, vy, sz, dr] of data.vias || []) {
        const wx = toX(vy), wz = toZ(vx);
        // F.Cu annular ring
        const ring = new THREE.Mesh(new THREE.CylinderGeometry(sz * 0.5, sz * 0.5, cuH * 1.05, 16), viaCuMat);
        ring.position.set(wx, yFcu + cuH * 0.5, wz);
        contextGroup.add(ring);
        // Plated via barrel plunging down through dielectric to In1.Cu/In2.Cu
        const barrel = new THREE.Mesh(
          new THREE.CylinderGeometry(Math.max(0.06, dr * 0.58), Math.max(0.06, dr * 0.58), barrelH, 12),
          viaCuMat
        );
        barrel.position.set(wx, barrelY, wz);
        contextGroup.add(barrel);
        // Dark drilled center bore
        const hole = new THREE.Mesh(
          new THREE.CylinderGeometry(Math.max(0.04, dr * 0.46), Math.max(0.04, dr * 0.46), barrelH + 0.012, 12),
          viaHoleMat
        );
        hole.position.set(wx, barrelY, wz);
        contextGroup.add(hole);
      }

      this._nbrMesh = contextGroup;
      boardGroup.add(contextGroup);

      // 5. Active Differential Pair Copper (/ADC/D3A_P gold-copper, /ADC/D3A_N cyan-copper)
      const buildPolylineCopper = (pts, widthMm, colorHex, emissiveHex) => {
        const group = new THREE.Group();
        const mat = new THREE.MeshStandardMaterial({
          color: colorHex,
          emissive: emissiveHex,
          emissiveIntensity: 0.42,
          metalness: 0.82,
          roughness: 0.18,
        });
        const capGeo = new THREE.CylinderGeometry(widthMm * 0.52, widthMm * 0.52, cuH, 10);
        for (let i = 0; i < pts.length - 1; i++) {
          const x1 = toX(pts[i][1]), z1 = toZ(pts[i][0]);
          const x2 = toX(pts[i + 1][1]), z2 = toZ(pts[i + 1][0]);
          const len = Math.hypot(x2 - x1, z2 - z1);
          if (len < 1e-4) continue;
          const bar = new THREE.Mesh(new THREE.BoxGeometry(len, cuH, widthMm), mat);
          bar.position.set(0.5 * (x1 + x2), yFcu + cuH * 0.5, 0.5 * (z1 + z2));
          bar.rotation.y = -Math.atan2(z2 - z1, x2 - x1);
          group.add(bar);
          const cap = new THREE.Mesh(capGeo, mat);
          cap.position.set(x1, yFcu + cuH * 0.5, z1);
          group.add(cap);
        }
        return group;
      };
      boardGroup.add(buildPolylineCopper(data.pts_p, data.trace_width_mm, 0xffcc33, 0xa15500));
      boardGroup.add(buildPolylineCopper(data.pts_n, data.trace_width_mm, 0x38f2ff, 0x006c85));

      const padPosMat = new THREE.MeshStandardMaterial({ color: 0xffe45e, emissive: 0xb45309, emissiveIntensity: 0.45, metalness: 0.88, roughness: 0.16 });
      const padNegMat = new THREE.MeshStandardMaterial({ color: 0x52f8ff, emissive: 0x0284c7, emissiveIntensity: 0.45, metalness: 0.88, roughness: 0.16 });
      for (const pad of data.pads) {
        const mat = pad.role === "pos" ? padPosMat : padNegMat;
        let mesh;
        if (pad.shape === "circle") {
          mesh = new THREE.Mesh(new THREE.CylinderGeometry(pad.sx * 0.5, pad.sx * 0.5, cuH * 1.18, 20), mat);
        } else {
          mesh = new THREE.Mesh(new THREE.BoxGeometry(pad.sy, cuH * 1.18, pad.sx), mat);
        }
        mesh.position.set(toX(pad.y), yFcu + cuH * 0.58, toZ(pad.x));
        boardGroup.add(mesh);
      }

      // 6. Clean Volumetric Dielectric Field Voxels (3D glowing volume bars filling the dielectric
      //    directly between In1.Cu and F.Cu under D3A_P (+V) and D3A_N (-V) — no cluttering traveling field lines!)
      this._buildVolumetricWaveVoxels(boardGroup, stations);

      // 7. Stationary Click-Anywhere 3D Cross-Section Plane (translucent live |E| volume slice + forward arrow)
      this._sliceGroup = new THREE.Group();
      boardGroup.add(this._sliceGroup);
      this._placeSliceAtStation(this._sliceK, locEl, metricsEl);

      // Click-to-place raycaster on 3D viewport
      const raycaster = new THREE.Raycaster();
      const downPos = { x: 0, y: 0 };
      renderer.domElement.addEventListener("pointerdown", (ev) => {
        downPos.x = ev.clientX;
        downPos.y = ev.clientY;
      });
      renderer.domElement.addEventListener("pointerup", (ev) => {
        if (ev.button !== 0) return;
        if (Math.hypot(ev.clientX - downPos.x, ev.clientY - downPos.y) > 5) return;
        const rect = renderer.domElement.getBoundingClientRect();
        const ndc = new THREE.Vector2(
          ((ev.clientX - rect.left) / rect.width) * 2 - 1,
          -((ev.clientY - rect.top) / rect.height) * 2 + 1
        );
        raycaster.setFromCamera(ndc, camera);
        const hits = raycaster.intersectObject(pickPlane);
        if (hits.length > 0) {
          const hit = hits[0].point;
          let bestK = this._sliceK;
          let bestD2 = Infinity;
          for (let k = 0; k < N; k++) {
            const st = stations[k];
            const d2 = (hit.x - st.mx) ** 2 + (hit.z - st.mz) ** 2;
            if (d2 < bestD2) {
              bestD2 = d2;
              bestK = k;
            }
          }
          this._showSlice = true;
          this._sliceGroup.visible = true;
          this._root.querySelector("[data-slice]").classList.add("active");
          this._placeSliceAtStation(bestK, locEl, metricsEl);
        }
      });

      // Scrubbing on the right-hand scope strip moves the cross-section across all 31.8 mm!
      let scrubbing = false;
      const scrubAtClientX = (clientX) => {
        const rect = scopeCanvas.getBoundingClientRect();
        const padL = 36, padR = 10;
        const frac = Math.max(0, Math.min(1, (clientX - rect.left - padL) / Math.max(1, rect.width - padL - padR)));
        const k = Math.round(frac * (N - 1));
        if (k !== this._sliceK) {
          this._placeSliceAtStation(k, locEl, metricsEl);
        }
      };
      scopeCanvas.addEventListener("pointerdown", (ev) => {
        scrubbing = true;
        scopeCanvas.setPointerCapture(ev.pointerId);
        scrubAtClientX(ev.clientX);
      });
      scopeCanvas.addEventListener("pointermove", (ev) => {
        if (scrubbing) scrubAtClientX(ev.clientX);
      });
      scopeCanvas.addEventListener("pointerup", () => { scrubbing = false; });

      // Camera presets
      const setCam = (preset) => {
        if (preset === "top") {
          camera.position.set(0.0, 15.5, 0.01);
          controls.target.set(0.0, 0.35, 0.4);
        } else if (preset === "meander") {
          camera.position.set(-4.8, 3.8, 4.9);
          controls.target.set(-3.1, 0.4, 0.6);
        } else if (preset === "slice") {
          const st = stations[this._sliceK];
          const yScale = this._boardGroup.scale.y;
          camera.position.set(st.mx - st.tx * 2.5 + st.dx * 0.6, 0.42 * yScale + 0.35, st.mz - st.tz * 2.5 + st.dz * 0.6);
          controls.target.set(st.mx + st.tx * 0.35, 0.14 * yScale, st.mz + st.tz * 0.35);
        } else {
          camera.position.set(-2.2, 8.2, 11.4);
          controls.target.set(0.2, 0.35, 0.35);
        }
        controls.update();
      };
      setCam("iso");

      // Bind UI controls
      const playBtn = this._root.querySelector("[data-play]");
      playBtn.addEventListener("click", () => {
        this._playing = !this._playing;
        playBtn.textContent = this._playing ? "❚❚ Pause" : "▶ Play";
        playBtn.classList.toggle("active", this._playing);
      });
      this._root.querySelector("[data-reset]").addEventListener("click", () => {
        this._waveWasm.wave_reset(this._exciteMode);
        this._scopeHist.fill(0);
      });
      for (const b of this._root.querySelectorAll("[data-mode]")) {
        b.addEventListener("click", () => {
          this._exciteMode = Number(b.getAttribute("data-mode"));
          for (const ob of this._root.querySelectorAll("[data-mode]")) {
            ob.classList.toggle("active", ob === b);
          }
          this._waveWasm.wave_reset(this._exciteMode);
          this._scopeHist.fill(0);
        });
      }
      const voidBtn = this._root.querySelector("[data-void]");
      voidBtn.addEventListener("click", () => {
        this._splitVoid = !this._splitVoid;
        voidBtn.classList.toggle("active", this._splitVoid);
        this._in1MidMesh.visible = !this._splitVoid;
        this._voidGroup.visible = this._splitVoid;
        this._configureWaveEngine();
        this._placeSliceAtStation(this._sliceK, locEl, metricsEl);
      });
      for (const zb of this._root.querySelectorAll("[data-zscale]")) {
        zb.addEventListener("click", () => {
          this._zScale = Number(zb.getAttribute("data-zscale")) || 1.0;
          this._boardGroup.scale.y = this._zScale;
          for (const ob of this._root.querySelectorAll("[data-zscale]")) {
            ob.classList.toggle("active", ob === zb);
          }
        });
      }
      const sliceBtn = this._root.querySelector("[data-slice]");
      sliceBtn.addEventListener("click", () => {
        this._showSlice = !this._showSlice;
        sliceBtn.classList.toggle("active", this._showSlice);
        this._sliceGroup.visible = this._showSlice;
      });
      const nbrBtn = this._root.querySelector("[data-nbr]");
      nbrBtn.addEventListener("click", () => {
        this._showNeighbors = !this._showNeighbors;
        nbrBtn.classList.toggle("active", this._showNeighbors);
        this._nbrMesh.visible = this._showNeighbors;
      });
      for (const b of this._root.querySelectorAll("[data-cam]")) {
        b.addEventListener("click", () => setCam(b.getAttribute("data-cam")));
      }

      this._ro = new ResizeObserver(() => {
        const w = vp3d.clientWidth;
        const h = vp3d.clientHeight;
        if (w > 0 && h > 0) {
          camera.aspect = w / h;
          camera.updateProjectionMatrix();
          renderer.setSize(w, h);
        }
      });
      this._ro.observe(vp3d);

      statusEl.style.display = "none";
      hudEl.style.display = "block";
      badgeEl.textContent = `LVDS_ADC 31.8 mm · Z_diff = ${this._zIntact.toFixed(1)} Ω`;

      const animate = () => {
        this._raf = requestAnimationFrame(animate);
        let tPs = this._lastTPs || 0;
        if (this._playing) {
          tPs = this._waveWasm.wave_step(5);
          this._lastTPs = tPs;
        }
        const waveV = new Float32Array(this._waveWasm.memory.buffer, this._waveWasm.wave_v_ptr(), N);
        const vAtSlice = waveV[this._sliceK];
        if (this._playing) {
          this._scopeHist[this._scopePtr] = vAtSlice;
          this._scopePtr = (this._scopePtr + 1) % this._scopeHist.length;
          this._phaseDot = (this._phaseDot + 0.015 * Math.sign(vAtSlice || 1) * (0.3 + 1.3 * Math.min(1.2, Math.abs(vAtSlice)))) % 1;
          if (this._phaseDot < 0) this._phaseDot += 1;
        }

        // Update 3D volumetric dielectric wave voxels under D3A_P (+V), D3A_N (-V), and gap!
        this._updateVolumetricWaveVoxels(waveV);

        // Pulse the stationary 3D cut-plane volumetric |E| slice texture opacity with live wave
        if (this._slicePlaneMat) {
          const av = Math.min(1.15, Math.abs(vAtSlice));
          this._slicePlaneMat.opacity = 0.34 + 0.62 * Math.pow(Math.min(1, av * 1.15), 0.65);
        }

        // Render live 60 FPS "Looking Forward" 2D cross-section & scaled oscilloscope on the right!
        this._draw2dCrossSection(xsCanvas, vAtSlice);
        this._drawScopeStrip(scopeCanvas, waveV, tPs);

        const st = stations[this._sliceK];
        const inVoid = this._splitVoid && this._sliceK >= this._VOID_K0 && this._sliceK <= this._VOID_K1;
        const vDiffMv = vAtSlice * 1000;
        const zTag = this._zScale === 1 ? "Z: 1× true scale" : `Z: ${this._zScale}× exaggerated`;
        hudEl.innerHTML =
          `<div class="z-hero-row"><span class="z-hero-lbl">Local Z_diff</span>` +
          `<span class="z-hero-val${inVoid ? " void" : ""}">${this._sliceMetrics.zDiff.toFixed(2)} Ω</span>` +
          `${inVoid ? '<span class="void-alert">OVER SPLIT VOID</span>' : ""}</div>` +
          `<div>t = <strong>${tPs.toFixed(1)} ps</strong> · ${zTag} · ` +
          `${this._splitVoid ? '<span class="void-alert">In1.Cu SPLIT VOID (1.6 mm)</span>' : "In1.Cu Intact GND"}</div>` +
          `<div class="live-line">Slice @ s = ${st.sMm.toFixed(2)} mm · V_diff = ${vDiffMv >= 0 ? "+" : ""}${vDiffMv.toFixed(0)} mV</div>`;

        controls.update();
        renderer.render(scene, camera);
      };
      animate();
    } catch (err) {
      statusEl.textContent = `3D LVDS viewer error: ${err.message}`;
      badgeEl.textContent = "Load failed";
    }
  }

  _solveNominalAndVoidImpedances() {
    const d = this._data;
    this._waveWasm.solve_cross_section(1, d.trace_width_mm, d.nominal_gap_mm, d.h_diel_mm, d.dk, 0.9256, 4.5, d.cu_t_mm, 0.0152, 3.5, 0.8, 0.0);
    const mOk = new Float64Array(this._waveWasm.memory.buffer, this._waveWasm.metrics_ptr(), 12);
    this._zIntact = mOk[0];
    this._vpIntact = mOk[5];

    this._waveWasm.solve_cross_section(1, d.trace_width_mm, d.nominal_gap_mm, d.h_diel_mm, d.dk, 0.9256, 4.5, d.cu_t_mm, 0.0152, 3.5, 0.8, 1.6);
    const mVoid = new Float64Array(this._waveWasm.memory.buffer, this._waveWasm.metrics_ptr(), 12);
    this._zVoid = mVoid[0];
    this._vpVoid = mVoid[5];
  }

  _configureWaveEngine() {
    const k0 = this._splitVoid ? this._VOID_K0 : 0;
    const k1 = this._splitVoid ? this._VOID_K1 : 0;
    this._waveWasm.wave_configure_line(
      this._data.length_mm,
      this._zIntact,
      this._vpIntact,
      this._zVoid,
      this._vpVoid,
      k0,
      k1
    );
    this._waveWasm.wave_reset(this._exciteMode);
    this._scopeHist.fill(0);
  }

  // Clean volumetric EM field voxels inside the FR408HR dielectric (160 stations x 3 rows: P, gap, N)
  _buildVolumetricWaveVoxels(parent, stations) {
    const THREE = this._THREE;
    const { yIn1, yFcu } = this._zSpec;
    const N = stations.length;
    const count = N * 3; // 0: under D3A_P, 1: gap dielectric volume, 2: under D3A_N
    const geo = new THREE.BoxGeometry(0.24, yFcu - yIn1, 0.145);
    const mat = new THREE.MeshBasicMaterial({
      color: 0xffffff,
      transparent: true,
      opacity: 0.78,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
    });
    const inst = new THREE.InstancedMesh(geo, mat, count);
    inst.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    // Initialize instanceColor buffer
    const initC = new THREE.Color(0x000000);
    for (let i = 0; i < count; i++) inst.setColorAt(i, initC);
    inst.instanceColor.needsUpdate = true;

    this._voxelInst = inst;
    this._voxelDummy = new THREE.Object3D();
    this._voxelCol = new THREE.Color();
    parent.add(inst);
  }

  _updateVolumetricWaveVoxels(waveV) {
    const inst = this._voxelInst;
    const dummy = this._voxelDummy;
    const col = this._voxelCol;
    const { yIn1, yFcu } = this._zSpec;
    const yMid = 0.5 * (yIn1 + yFcu);
    const stations = this._stations;
    const N = this._N;

    for (let k = 0; k < N; k++) {
      const st = stations[k];
      const vRaw = waveV[k];
      const av = Math.min(1.2, Math.abs(vRaw));
      const u = Math.pow(Math.min(1, av * 1.1), 0.65);
      const yaw = -Math.atan2(st.tz, st.tx);

      // 3 volumetric pixels per station: P (+V), Center Gap (|E| coupling), N (-V)
      const entries = [
        [k * 3 + 0, st.px, st.pz, vRaw, 1.05],
        [k * 3 + 1, st.mx, st.mz, 0.0, 0.75],
        [k * 3 + 2, st.nx, st.nz, -vRaw, 1.05],
      ];

      for (const [idx, x, z, signedV, wScale] of entries) {
        if (av < 0.04) {
          dummy.position.set(x, yMid, z);
          dummy.scale.set(0.001, 0.001, 0.001);
          dummy.updateMatrix();
          inst.setMatrixAt(idx, dummy.matrix);
          col.setRGB(0, 0, 0);
          inst.setColorAt(idx, col);
          continue;
        }
        // Subtle volumetric height bloom inside & slightly above the dielectric!
        const hScale = 0.35 + 1.35 * u;
        dummy.position.set(x, yIn1 + 0.5 * (yFcu - yIn1) * hScale, z);
        dummy.rotation.set(0, yaw, 0);
        dummy.scale.set(1.0, hScale, wScale);
        dummy.updateMatrix();
        inst.setMatrixAt(idx, dummy.matrix);

        if (signedV === 0.0) {
          // Center gap volumetric coupling glow (mint-white)
          col.setRGB(0.28 * u, 0.95 * u, 0.85 * u);
        } else if (signedV > 0) {
          // +V dielectric column (gold to warm white)
          col.setRGB(1.0 * u, (0.78 + 0.22 * u) * u, 0.22 * u * u);
        } else {
          // -V dielectric column (cyan to icy white)
          col.setRGB(0.15 * u * u, (0.85 + 0.15 * u) * u, 1.0 * u);
        }
        inst.setColorAt(idx, col);
      }
    }
    inst.instanceMatrix.needsUpdate = true;
    inst.instanceColor.needsUpdate = true;
  }

  _placeSliceAtStation(k, locEl, metricsEl) {
    const THREE = this._THREE;
    this._sliceK = Math.max(0, Math.min(this._N - 1, k));
    const st = this._stations[this._sliceK];
    const d = this._data;
    const inVoid = this._splitVoid && this._sliceK >= this._VOID_K0 && this._sliceK <= this._VOID_K1;
    const voidMm = inVoid ? 1.6 : 0.0;
    const localGap = Math.max(0.06, Math.min(0.55, st.gapMm));
    // Measured local asymmetric neighbor copper clearances (P-side = cpLeft, N-side = cpRight).
    // When a side has no neighbor within the +/-0.85 mm window (>= 0.82 mm), pass 0.0 (open).
    const cpP = st.cpLeft < 0.82 ? Math.max(0.10, st.cpLeft) : 0.0;
    const cpN = st.cpRight < 0.82 ? Math.max(0.10, st.cpRight) : 0.0;
    const realCpGap = st.cpMin < 0.82 ? Math.max(0.10, st.cpMin) : 0.0;
    if (typeof this._sliceWasm.set_coplanar_lr === "function") {
      this._sliceWasm.set_coplanar_lr(cpP, cpN);
    }

    this._sliceWasm.solve_cross_section(
      1, // differential microstrip
      d.trace_width_mm,
      localGap,
      d.h_diel_mm,
      d.dk,
      0.9256,
      4.5,
      d.cu_t_mm,
      0.0152,
      3.5,
      realCpGap,
      voidMm
    );

    const mem = this._sliceWasm.memory.buffer;
    const m = new Float64Array(mem, this._sliceWasm.metrics_ptr(), 12);
    const hw = this._sliceWasm.heatmap_width();
    const hh = this._sliceWasm.heatmap_height();
    const emag = new Float32Array(mem, this._sliceWasm.emag_ptr(), hw * hh);
    const phi = new Float32Array(mem, this._sliceWasm.phi_ptr(), hw * hh);

    this._sliceHw = hw;
    this._sliceHh = hh;
    this._sliceEmag = new Float32Array(emag);
    this._slicePhi = new Float32Array(phi);
    // Physical-millimeter RK2 streamlines (dxMm vs dzMm corrected)
    this._sliceLines = traceDiffFieldLines(
      this._slicePhi,
      this._sliceEmag,
      hw,
      hh,
      this._zSpec.sliceW,
      this._zSpec.zWinSpan
    );
    this._sliceInVoid = inVoid;
    this._sliceLocalGap = localGap;

    const vals = [];
    for (let i = 0; i < emag.length; i++) if (emag[i] > 0) vals.push(emag[i]);
    vals.sort((a, b) => a - b);
    this._sliceEScale = vals.length ? vals[Math.floor(vals.length * 0.95)] : 1.0;

    this._sliceMetrics = {
      zDiff: m[0],
      zOdd: m[1],
      zEven: m[2],
      zCm: m[3],
      epsEff: m[4],
      vp: m[5],
    };

    const fmtClr = (mm) => (mm >= 1.18 ? ">1.2 mm" : `${(mm * 1000).toFixed(0)} µm`);
    const dispLeft = st.pOnLeftWhenFwd ? st.cpLeft : st.cpRight;
    const dispRight = st.pOnLeftWhenFwd ? st.cpRight : st.cpLeft;
    const nbrStr = st.cpMin >= 0.82
      ? `Open (${fmtClr(st.cpMin)})`
      : `L ${fmtClr(dispLeft)} · R ${fmtClr(dispRight)}`;

    locEl.textContent = `s = ${st.sMm.toFixed(2)} mm · S = ${(localGap * 1000).toFixed(0)} µm`;
    metricsEl.innerHTML = `
      <div class="metric-cell hero"><span class="metric-k">Z_diff (Local Cut)</span><span class="metric-v ${inVoid ? "red" : "green"}">${m[0].toFixed(2)} Ω</span></div>
      <div class="metric-cell"><span class="metric-k">Z_odd / Z_even</span><span class="metric-v cyan">${m[1].toFixed(1)} / ${m[2].toFixed(1)} Ω</span></div>
      <div class="metric-cell"><span class="metric-k">Neighbor Cu</span><span class="metric-v gold">${nbrStr}</span></div>
      <div class="metric-cell" style="grid-column: 1 / -1;"><span class="metric-k">ε_eff / v_p</span><span class="metric-v">${m[4].toFixed(2)} · ${(m[5] / 1e8).toFixed(2)}×10⁸ m/s</span></div>
    `;

    // Rebuild stationary 3D cut-plane volumetric |E| slice (clean heatmap plane + border + forward arrow!)
    while (this._sliceGroup.children.length > 0) {
      const ch = this._sliceGroup.children.pop();
      if (ch.geometry) ch.geometry.dispose();
      if (ch.material) {
        if (ch.material.map) ch.material.map.dispose();
        ch.material.dispose();
      }
    }

    const { sliceW, sliceH, yBot } = this._zSpec;

    // Build crisp RGBA |E| volume texture for the upright 3D cut plane
    const rgba = new Uint8Array(hw * hh * 4);
    const scale = Math.max(1e-6, this._sliceEScale);
    for (let j = 0; j < hh; j++) {
      for (let i = 0; i < hw; i++) {
        const v = emag[j * hw + i];
        const p = (j * hw + i) * 4;
        if (v < 0) {
          const code = Math.round(-v);
          if (code === 1) {
            rgba[p] = 255; rgba[p + 1] = 224; rgba[p + 2] = 75; rgba[p + 3] = 240;
          } else if (code === 2) {
            rgba[p] = 40; rgba[p + 1] = 242; rgba[p + 2] = 255; rgba[p + 3] = 240;
          } else {
            rgba[p] = 201; rgba[p + 1] = 136; rgba[p + 2] = 69; rgba[p + 3] = 210;
          }
        } else {
          const norm = Math.pow(Math.min(1, v / scale), 0.56);
          const [r, g, b] = brightHeatmapRgb(norm);
          rgba[p] = r; rgba[p + 1] = g; rgba[p + 2] = b;
          rgba[p + 3] = norm < 0.05 ? 25 : Math.round(70 + 175 * norm);
        }
      }
    }
    const sliceTex = new THREE.DataTexture(rgba, hw, hh, THREE.RGBAFormat);
    sliceTex.magFilter = THREE.LinearFilter;
    sliceTex.minFilter = THREE.LinearFilter;
    sliceTex.needsUpdate = true;

    const planeGeo = new THREE.PlaneGeometry(sliceW, sliceH);
    this._slicePlaneMat = new THREE.MeshBasicMaterial({
      map: sliceTex,
      transparent: true,
      opacity: 0.78,
      side: THREE.DoubleSide,
      depthWrite: false,
    });
    const planeMesh = new THREE.Mesh(planeGeo, this._slicePlaneMat);
    planeMesh.position.y = yBot + sliceH * 0.5;
    this._sliceGroup.add(planeMesh);

    // Crisp glowing cut-plane frame
    const border = new THREE.LineSegments(
      new THREE.EdgesGeometry(planeGeo),
      new THREE.LineBasicMaterial({ color: inVoid ? 0xff4d6d : 0x70ff9c })
    );
    border.position.y = yBot + sliceH * 0.5;
    this._sliceGroup.add(border);

    // Crisp green 3D "Looking Forward" arrow at top of cut frame
    const fwdDirLocalZ = st.pOnLeftWhenFwd ? -1 : 1;
    const fwdShaft = new THREE.Mesh(
      new THREE.CylinderGeometry(0.022, 0.022, 0.45, 8),
      new THREE.MeshBasicMaterial({ color: 0x70ff9c })
    );
    fwdShaft.rotation.x = Math.PI / 2;
    fwdShaft.position.set(0, yBot + sliceH + 0.012, fwdDirLocalZ * 0.22);
    this._sliceGroup.add(fwdShaft);
    const fwdHead = new THREE.Mesh(
      new THREE.ConeGeometry(0.068, 0.17, 8),
      new THREE.MeshBasicMaterial({ color: 0x70ff9c })
    );
    fwdHead.rotation.x = fwdDirLocalZ > 0 ? Math.PI / 2 : -Math.PI / 2;
    fwdHead.position.set(0, yBot + sliceH + 0.012, fwdDirLocalZ * 0.49);
    this._sliceGroup.add(fwdHead);

    this._sliceGroup.position.set(st.mx, 0, st.mz);
    this._sliceGroup.rotation.y = st.rotY;
    this._sliceGroup.visible = this._showSlice;

    this._scopeHist.fill(0);
  }

  _draw2dCrossSection(canvas, vAtSlice) {
    if (!this._sliceEmag) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const rect = canvas.getBoundingClientRect();
    const cssW = Math.max(260, Math.round(rect.width));
    const cssH = Math.max(240, Math.round(rect.height));
    if (canvas.width !== Math.round(cssW * dpr) || canvas.height !== Math.round(cssH * dpr)) {
      canvas.width = Math.round(cssW * dpr);
      canvas.height = Math.round(cssH * dpr);
    }
    const ctx = canvas.getContext("2d");
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    ctx.fillStyle = "#030b17";
    ctx.fillRect(0, 0, cssW, cssH);

    const padL = 12, padR = 12, padT = 30, padB = 22;
    const plotW = cssW - padL - padR;
    const plotH = cssH - padT - padB;

    const hw = this._sliceHw;
    const hh = this._sliceHh;
    const emag = this._sliceEmag;
    const st = this._stations[this._sliceK];
    const flipX = !st.pOnLeftWhenFwd;

    const av = Math.min(1.2, Math.abs(vAtSlice));
    const pulseGain = 0.28 + 0.72 * Math.pow(Math.min(1, av * 1.2), 0.62);
    const isNeg = vAtSlice < -0.02;

    if (!this._offCanvas) {
      this._offCanvas = document.createElement("canvas");
      this._offCanvas.width = hw;
      this._offCanvas.height = hh;
      this._offCtx = this._offCanvas.getContext("2d");
      this._offImg = this._offCtx.createImageData(hw, hh);
    }
    const imgData = this._offImg.data;
    const scale = Math.max(1e-6, this._sliceEScale);

    for (let j = 0; j < hh; j++) {
      const py = hh - 1 - j;
      for (let i = 0; i < hw; i++) {
        const srcI = flipX ? hw - 1 - i : i;
        const v = emag[j * hw + srcI];
        const p = (py * hw + i) * 4;
        if (v < 0) {
          const code = Math.round(-v);
          if (code === 1) {
            const glow = 0.55 + 0.45 * pulseGain;
            if (!isNeg) {
              imgData[p] = Math.round(255 * glow);
              imgData[p + 1] = Math.round(215 * glow);
              imgData[p + 2] = Math.round(55 * glow);
            } else {
              imgData[p] = Math.round(30 * glow);
              imgData[p + 1] = Math.round(238 * glow);
              imgData[p + 2] = Math.round(255 * glow);
            }
            imgData[p + 3] = 255;
          } else if (code === 2) {
            const glow = 0.55 + 0.45 * pulseGain;
            if (!isNeg) {
              imgData[p] = Math.round(25 * glow);
              imgData[p + 1] = Math.round(240 * glow);
              imgData[p + 2] = Math.round(255 * glow);
            } else {
              imgData[p] = Math.round(255 * glow);
              imgData[p + 1] = Math.round(215 * glow);
              imgData[p + 2] = Math.round(55 * glow);
            }
            imgData[p + 3] = 255;
          } else {
            imgData[p] = 212;
            imgData[p + 1] = 142;
            imgData[p + 2] = 68;
            imgData[p + 3] = 255;
          }
        } else {
          const norm = Math.pow(Math.min(1, v / scale), 0.54) * pulseGain;
          const [r, g, b] = brightHeatmapRgb(norm);
          imgData[p] = r;
          imgData[p + 1] = g;
          imgData[p + 2] = b;
          imgData[p + 3] = 255;
        }
      }
    }
    this._offCtx.putImageData(this._offImg, 0, 0);
    ctx.imageSmoothingEnabled = true;
    ctx.drawImage(this._offCanvas, padL, padT, plotW, plotH);

    const yDielTop = padT + (1 - 0.3726) * plotH;
    const yIn1Top = padT + (1 - 0.127) * plotH;
    ctx.save();
    ctx.strokeStyle = "rgba(135, 225, 255, 0.34)";
    ctx.setLineDash([4, 4]);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(padL, yDielTop);
    ctx.lineTo(padL + plotW, yDielTop);
    ctx.stroke();
    ctx.restore();

    if (this._sliceInVoid) {
      ctx.save();
      ctx.strokeStyle = "#ff4d6d";
      ctx.lineWidth = 2;
      ctx.strokeRect(padL + plotW * 0.04, yIn1Top - 2, plotW * 0.92, 14);
      ctx.fillStyle = "#ff6b86";
      ctx.font = "700 10px 'KiCad Stroke', Consolas, monospace";
      ctx.textAlign = "center";
      ctx.fillText("In1.Cu SPLIT VOID (RETURN → In2.Cu)", padL + plotW * 0.5, yIn1Top + 9);
      ctx.restore();
    }

    // Electric field streamlines + live polarity arrowheads
    const toPxX = (uNorm) => padL + ((flipX ? 0.5 - uNorm : 0.5 + uNorm) * plotW);
    const toPxY = (vNorm) => padT + (1 - vNorm) * plotH;

    ctx.save();
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    for (const line of this._sliceLines) {
      if (line.pts.length < 4) continue;
      ctx.beginPath();
      for (let i = 0; i < line.pts.length; i++) {
        const px = toPxX(line.pts[i][0]);
        const py = toPxY(line.pts[i][1]);
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      const alpha = (line.kind === "pair" ? 0.45 : 0.32) + 0.55 * pulseGain;
      ctx.strokeStyle = line.kind === "pair"
        ? `rgba(255, 245, 165, ${alpha.toFixed(2)})`
        : `rgba(120, 235, 255, ${alpha.toFixed(2)})`;
      ctx.lineWidth = line.kind === "pair" ? 1.5 : 1.1;
      ctx.stroke();

      const mid = Math.floor(line.pts.length * 0.48);
      const p0 = line.pts[Math.max(0, mid - 1)];
      const p1 = line.pts[Math.min(line.pts.length - 1, mid + 1)];
      const ax = toPxX(p0[0]), ay = toPxY(p0[1]);
      const bx = toPxX(p1[0]), by = toPxY(p1[1]);
      let ang = Math.atan2(by - ay, bx - ax);
      if (isNeg) ang += Math.PI;
      const mx = 0.5 * (ax + bx), my = 0.5 * (ay + by);
      const sz = 4.4 + 1.6 * Math.min(1, av);
      ctx.fillStyle = isNeg ? `rgba(255, 115, 200, ${Math.min(1, alpha + 0.15).toFixed(2)})` : `rgba(255, 238, 110, ${Math.min(1, alpha + 0.15).toFixed(2)})`;
      ctx.beginPath();
      ctx.moveTo(mx + Math.cos(ang) * sz, my + Math.sin(ang) * sz);
      ctx.lineTo(mx + Math.cos(ang + 2.45) * sz * 0.78, my + Math.sin(ang + 2.45) * sz * 0.78);
      ctx.lineTo(mx + Math.cos(ang - 2.45) * sz * 0.78, my + Math.sin(ang - 2.45) * sz * 0.78);
      ctx.closePath();
      ctx.fill();

      if (av > 0.08 && line.kind === "pair") {
        const fIdx = Math.floor(this._phaseDot * (line.pts.length - 1));
        const fp = line.pts[fIdx];
        ctx.fillStyle = "#ffffff";
        ctx.beginPath();
        ctx.arc(toPxX(fp[0]), toPxY(fp[1]), 2.0, 0, Math.PI * 2);
        ctx.fill();
      }
    }
    ctx.restore();

    ctx.strokeStyle = this._sliceInVoid ? "#ff4d6d" : "#1579a8";
    ctx.lineWidth = 1.25;
    ctx.strokeRect(padL, padT, plotW, plotH);

    const posLabel = isNeg ? "D3A_P (−V)" : "D3A_P (+V)";
    const negLabel = isNeg ? "D3A_N (+V)" : "D3A_N (−V)";
    const leftLabel = flipX ? negLabel : posLabel;
    const rightLabel = flipX ? posLabel : negLabel;
    const leftCol = (flipX ? !isNeg : isNeg) ? "#38f6ff" : "#ffe45e";
    const rightCol = (flipX ? !isNeg : isNeg) ? "#ffe45e" : "#38f6ff";

    ctx.font = "700 11px 'KiCad Stroke', Consolas, monospace";
    ctx.textAlign = "left";
    ctx.fillStyle = leftCol;
    ctx.fillText(`◀ ${leftLabel}`, padL + 2, 19);
    ctx.textAlign = "right";
    ctx.fillStyle = rightCol;
    ctx.fillText(`${rightLabel} ▶`, padL + plotW - 2, 19);

    ctx.textAlign = "center";
    ctx.fillStyle = av > 0.12 ? (isNeg ? "#ff77c8" : "#70ff9c") : "#7dbad6";
    const mv = vAtSlice * 1000;
    ctx.fillText(`V_diff = ${mv >= 0 ? "+" : ""}${mv.toFixed(0)} mV`, padL + plotW * 0.5, 19);

    ctx.font = "10px 'KiCad Stroke', Consolas, monospace";
    ctx.fillStyle = "#7cbcd8";
    ctx.textAlign = "left";
    ctx.fillText("±0.85 mm × 0.45 mm (Z scaled) · FR408HR", padL + 2, cssH - 7);
    ctx.textAlign = "right";
    ctx.fillStyle = "#e09f5a";
    ctx.fillText("In1.Cu GND", padL + plotW - 2, cssH - 7);
  }

  _drawScopeStrip(canvas, waveV, tPs) {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const rect = canvas.getBoundingClientRect();
    const cssW = Math.max(260, Math.round(rect.width));
    const cssH = Math.max(118, Math.round(rect.height));
    if (canvas.width !== Math.round(cssW * dpr) || canvas.height !== Math.round(cssH * dpr)) {
      canvas.width = Math.round(cssW * dpr);
      canvas.height = Math.round(cssH * dpr);
    }
    const ctx = canvas.getContext("2d");
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    ctx.fillStyle = "#020812";
    ctx.fillRect(0, 0, cssW, cssH);

    const padL = 36;
    const padR = 10;
    const w = cssW - padL - padR;
    const N = this._N;

    const drawYScale = (yTop, hBox) => {
      const yMid = yTop + hBox * 0.5;
      const yPlus = yMid - hBox * 0.40;  // +1.0 V
      const yMinus = yMid + hBox * 0.40; // -1.0 V
      ctx.strokeStyle = "rgba(80, 175, 220, 0.18)";
      ctx.lineWidth = 1;
      for (const yy of [yPlus, yMid, yMinus]) {
        ctx.beginPath();
        ctx.moveTo(padL, yy);
        ctx.lineTo(padL + w, yy);
        ctx.stroke();
      }
      ctx.font = "9px 'KiCad Stroke', Consolas, monospace";
      ctx.fillStyle = "#6faec9";
      ctx.textAlign = "right";
      ctx.fillText("+1V", padL - 4, yPlus + 3);
      ctx.fillText("0V", padL - 4, yMid + 3);
      ctx.fillText("−1V", padL - 4, yMinus + 3);
      return { yMid, scaleY: hBox * 0.40 };
    };

    // 1. Top strip: Spatial wave profile V_diff(s, t) along 0..31.8 mm (click/drag to scrub!)
    const topY0 = 15;
    const topH = 42;
    const { yMid: midTopY, scaleY: topScaleY } = drawYScale(topY0, topH);

    if (this._splitVoid) {
      const vx0 = padL + (this._VOID_K0 / (N - 1)) * w;
      const vx1 = padL + (this._VOID_K1 / (N - 1)) * w;
      ctx.fillStyle = "rgba(255, 65, 100, 0.28)";
      ctx.fillRect(vx0, topY0, Math.max(3, vx1 - vx0), topH);
    }

    ctx.beginPath();
    for (let k = 0; k < N; k++) {
      const x = padL + (k / (N - 1)) * w;
      const y = midTopY - Math.max(-1.25, Math.min(1.25, waveV[k])) * topScaleY;
      if (k === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = "#38f6ff";
    ctx.lineWidth = 1.8;
    ctx.stroke();

    const curX = padL + (this._sliceK / (N - 1)) * w;
    ctx.strokeStyle = "#70ff9c";
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(curX, topY0 - 1);
    ctx.lineTo(curX, topY0 + topH + 1);
    ctx.stroke();

    ctx.font = "9.5px 'KiCad Stroke', Consolas, monospace";
    ctx.fillStyle = "#8bcbe6";
    ctx.textAlign = "left";
    ctx.fillText("V_diff(s, t) ALONG 0–31.8 mm (SCRUB)", padL, 11);
    ctx.textAlign = "right";
    ctx.fillStyle = "#ffe45e";
    ctx.fillText(`t = ${tPs.toFixed(0)} ps`, padL + w, 11);

    // 2. Bottom strip: Oscilloscope probe V_diff(s₀, t) with +1V / 0V / -1V Y-scale
    const botY0 = 74;
    const botH = 44;
    const { yMid: midBotY, scaleY: botScaleY } = drawYScale(botY0, botH);

    const hist = this._scopeHist;
    const len = hist.length;
    ctx.beginPath();
    for (let i = 0; i < len; i++) {
      const idx = (this._scopePtr + i) % len;
      const x = padL + (i / (len - 1)) * w;
      const y = midBotY - Math.max(-1.25, Math.min(1.25, hist[idx])) * botScaleY;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = "#ffe45e";
    ctx.lineWidth = 1.8;
    ctx.stroke();

    ctx.font = "9.5px 'KiCad Stroke', Consolas, monospace";
    ctx.fillStyle = "#70ff9c";
    ctx.textAlign = "left";
    ctx.fillText("PROBE V_diff(s₀, t) [V]", padL, botY0 - 3);
    ctx.textAlign = "right";
    ctx.fillStyle = "#6faec9";
    ctx.fillText("±1.0 V FS", padL + w, botY0 - 3);
  }
}

if (!customElements.get("wn-fdtd-3d-viewer")) {
  customElements.define("wn-fdtd-3d-viewer", WnFdtd3dViewer);
}
