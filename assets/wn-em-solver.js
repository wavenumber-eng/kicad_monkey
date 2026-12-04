// Interactive Rust -> WebAssembly 2D Graded-Mesh Quasi-TEM Laplace & Live 60 FPS 3D-Strip FDTD Wave Widget
// Styled with the kicad-monkey Monkey Kit theme (KiCad Stroke webfont + Blue Phosphor / Cool Blueprint tokens).

const PRESETS = {
  fe50: {
    key: "fe50",
    label: "FE_50Z (/CH1/BNC_IN, F.Cu)",
    target: "50 Ω single-ended",
    mode: 0,
    w: 0.213,
    gap: 0.130,
    h: 0.1107,
    dk: 3.23,
    hUpper: 0.9256,
    dkUpper: 4.50,
    cuT: 0.0432,
    maskOn: true,
    maskT: 0.0152,
    maskDk: 3.5,
    cpGap: 0.50,
    voidW: 0.0,
  },
  fe100: {
    key: "fe100",
    label: "FE_100Z_Diff (/ADC Driver 1, F.Cu)",
    target: "100 Ω diff pair",
    mode: 1,
    w: 0.127,
    gap: 0.1302,
    h: 0.1107,
    dk: 3.23,
    hUpper: 0.9256,
    dkUpper: 4.50,
    cuT: 0.0432,
    maskOn: true,
    maskT: 0.0152,
    maskDk: 3.5,
    cpGap: 0.40,
    voidW: 0.0,
  },
  pcie: {
    key: "pcie",
    label: "PCIe Gen3 (/FPGA/MGT_RX0, In3.Cu)",
    target: "85 Ω stripline diff",
    mode: 2,
    w: 0.1479,
    gap: 0.127,
    h: 0.1107,
    dk: 3.66,
    hUpper: 0.9256,
    dkUpper: 4.50,
    cuT: 0.0175,
    maskOn: false,
    maskT: 0.0,
    maskDk: 3.5,
    cpGap: 0.0,
    voidW: 0.0,
  },
};

function heatmapRgb(t, isLight) {
  const c = Math.max(0, Math.min(1, t));
  const stops = isLight
    ? [
        [0.0, [244, 248, 252]],
        [0.25, [196, 224, 248]],
        [0.55, [0, 128, 200]],
        [0.80, [190, 48, 96]],
        [1.0, [110, 20, 120]],
      ]
    : [
        [0.0, [2, 5, 10]],
        [0.25, [4, 52, 92]],
        [0.55, [10, 145, 220]],
        [0.80, [255, 175, 45]],
        [1.0, [252, 255, 180]],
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
  return stops[stops.length - 1][1];
}

function themePalette() {
  const cs = getComputedStyle(document.documentElement);
  const isLight = document.documentElement.getAttribute("data-theme") === "light";
  const get = (name, fallback) => cs.getPropertyValue(name).trim() || fallback;
  return {
    isLight,
    bg: get("--mk-bg", isLight ? "#eef3f8" : "#02050a"),
    panel: get("--mk-panel", isLight ? "#e3ebf3" : "#040b13"),
    panelRaised: get("--mk-panel-raised", isLight ? "#f8fbfe" : "#071322"),
    border: get("--mk-border", isLight ? "#b8cadb" : "#04496b"),
    grid: get("--mk-grid", isLight ? "#cfdde9" : "#033752"),
    text: get("--mk-text", isLight ? "#162636" : "#c9edff"),
    textDim: get("--mk-text-dim", isLight ? "#496175" : "#72aeca"),
    accent: get("--mk-accent", isLight ? "#0066a6" : "#0aadff"),
    accentBright: get("--mk-accent-bright", isLight ? "#004c7d" : "#7bd3ff"),
    success: get("--mk-success", isLight ? "#1f6f43" : "#70ff86"),
    warning: get("--mk-warning", isLight ? "#9a6008" : "#ffc857"),
    error: get("--mk-error", isLight ? "#b42c36" : "#ff5a65"),
    font: get("--mk-body-font", "'KiCad Stroke', Consolas, monospace"),
  };
}

const WIDGET_STYLE = `
wn-em-solver {
  display: block;
  margin: 1.25rem 0;
  font-family: var(--mk-body-font, 'KiCad Stroke', Consolas, monospace);
  letter-spacing: var(--mk-body-tracking, 0.015em);
}
wn-em-solver .wn-em-card {
  border: 1px solid var(--mk-border, #04496b);
  border-radius: var(--mk-radius, 0);
  padding: 1rem 1.1rem;
  background: var(--mk-panel, #040b13);
  color: var(--mk-text, #c9edff);
  box-shadow: var(--mk-glow, none);
}
wn-em-solver .wn-em-head {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 0.6rem;
  padding-bottom: 0.75rem;
  margin-bottom: 0.85rem;
  border-bottom: 1px solid var(--mk-border, #04496b);
}
wn-em-solver .wn-em-title {
  font-family: var(--mk-heading-font, 'KiCad Stroke', monospace);
  font-size: 1.05rem;
  font-weight: 700;
  color: var(--mk-accent-bright, #7bd3ff);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
wn-em-solver .wn-em-sub {
  font-size: 0.82rem;
  color: var(--mk-text-dim, #72aeca);
  margin-top: 0.15rem;
}
wn-em-solver .wn-em-badge {
  font-family: var(--mk-body-font, 'KiCad Stroke', monospace);
  font-size: 0.78rem;
  font-weight: 400;
  padding: 0.25rem 0.6rem;
  border: 1px solid var(--mk-accent-dim, #066494);
  background: var(--mk-panel-raised, #071322);
  color: var(--mk-accent-bright, #7bd3ff);
}
wn-em-solver .wn-em-toolbar {
  display: flex;
  flex-wrap: wrap;
  gap: 0.45rem;
  margin-bottom: 0.85rem;
}
wn-em-solver .wn-em-btn {
  appearance: none;
  font-family: var(--mk-body-font, 'KiCad Stroke', monospace);
  font-size: 0.8rem;
  font-weight: 400;
  letter-spacing: 0.02em;
  padding: 0.32rem 0.65rem;
  border: 1px solid var(--mk-border, #04496b);
  border-radius: var(--mk-radius, 0);
  background: var(--mk-panel-raised, #071322);
  color: var(--mk-text, #c9edff);
  cursor: pointer;
  transition: border-color 120ms ease, color 120ms ease, box-shadow 120ms ease;
}
wn-em-solver .wn-em-btn:hover {
  border-color: var(--mk-accent, #0aadff);
  color: var(--mk-accent-bright, #7bd3ff);
}
wn-em-solver .wn-em-btn.is-active {
  border-color: var(--mk-accent, #0aadff);
  color: var(--mk-accent-bright, #7bd3ff);
  box-shadow: var(--mk-glow, none);
  font-weight: 700;
}
wn-em-solver .wn-em-btn-void {
  border-color: var(--mk-warning, #ffc857);
  color: var(--mk-warning, #ffc857);
}
wn-em-solver .wn-em-wave-pane {
  background: var(--mk-bg, #02050a);
  border: 1px solid var(--mk-border, #04496b);
  padding: 0.6rem 0.65rem;
  margin-bottom: 0.85rem;
}
wn-em-solver .wn-em-wave-pane canvas {
  width: 100%;
  height: auto;
  display: block;
  border: 1px solid var(--mk-grid, #033752);
  background: var(--mk-bg, #02050a);
  cursor: ew-resize;
}
wn-em-solver .wn-em-plots {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
  gap: 0.85rem;
  margin-bottom: 0.9rem;
}
wn-em-solver .wn-em-pane {
  background: var(--mk-bg, #02050a);
  border: 1px solid var(--mk-border, #04496b);
  padding: 0.6rem 0.65rem;
}
wn-em-solver .wn-em-pane-head {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: baseline;
  gap: 0.4rem;
  font-size: 0.8rem;
  color: var(--mk-text, #c9edff);
  margin-bottom: 0.45rem;
}
wn-em-solver .wn-em-pane-head strong {
  font-weight: 700;
  color: var(--mk-accent-bright, #7bd3ff);
}
wn-em-solver .wn-em-pane canvas {
  width: 100%;
  height: auto;
  display: block;
  border: 1px solid var(--mk-grid, #033752);
  background: var(--mk-bg, #02050a);
}
wn-em-solver .wn-em-readout {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(135px, 1fr));
  gap: 0.5rem;
  margin-bottom: 0.95rem;
}
wn-em-solver .wn-em-metric {
  background: var(--mk-panel-raised, #071322);
  border: 1px solid var(--mk-border, #04496b);
  padding: 0.45rem 0.65rem;
}
wn-em-solver .wn-em-metric-k {
  font-size: 0.72rem;
  color: var(--mk-text-dim, #72aeca);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
wn-em-solver .wn-em-metric-v {
  font-size: 0.95rem;
  font-weight: 700;
  margin-top: 0.15rem;
}
wn-em-solver .wn-em-controls {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
  gap: 0.65rem 0.9rem;
  font-size: 0.82rem;
  color: var(--mk-text, #c9edff);
}
wn-em-solver .wn-em-ctrl {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}
wn-em-solver .wn-em-ctrl strong {
  color: var(--mk-accent-bright, #7bd3ff);
  font-weight: 700;
}
wn-em-solver input[type="range"],
wn-em-solver input[type="checkbox"] {
  accent-color: var(--mk-accent, #0aadff);
}
wn-em-solver .wn-em-check {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding-top: 0.85rem;
  cursor: pointer;
}
wn-em-solver .wn-em-notice {
  margin-top: 0.9rem;
  padding: 0.55rem 0.75rem;
  border-left: 3px solid var(--mk-warning, #ffc857);
  border-top: 1px solid var(--mk-border, #04496b);
  border-right: 1px solid var(--mk-border, #04496b);
  border-bottom: 1px solid var(--mk-border, #04496b);
  background: var(--mk-panel-raised, #071322);
  font-size: 0.78rem;
  color: var(--mk-text-dim, #72aeca);
  line-height: 1.5;
}
wn-em-solver .wn-em-notice strong {
  color: var(--mk-warning, #ffc857);
}
`;

function ensureStyles() {
  if (document.getElementById("wn-em-solver-styles")) return;
  const st = document.createElement("style");
  st.id = "wn-em-solver-styles";
  st.textContent = WIDGET_STYLE;
  document.head.appendChild(st);
}

class WnEmSolver extends HTMLElement {
  connectedCallback() {
    if (this._mounted) return;
    this._mounted = true;
    ensureStyles();
    this._state = { ...PRESETS.fe50 };
    this._wasm = null;
    this._lastResult = null;
    this._playing = true;
    this._exciteMode = 0; // 0 = Gaussian Pulse, 1 = 35 ps Step
    this._modulateCross = true; // Animate 2D cross-section |E| with live wave V(s0, t)
    this._cutFrac = 0.35; // Cut plane position along the 24 mm trace (0..1)
    this._waveTimePs = 0;
    this._rafId = null;
    this._draggingCut = false;
    this._renderShell();
    this._loadWasm();

    this._themeObserver = new MutationObserver(() => {
      if (this._lastResult) this._drawStaticAndLive();
    });
    this._themeObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(() => {
        if (this._lastResult) this._drawStaticAndLive();
      });
    }
  }

  disconnectedCallback() {
    if (this._rafId !== null) {
      cancelAnimationFrame(this._rafId);
      this._rafId = null;
    }
    if (this._themeObserver) {
      this._themeObserver.disconnect();
      this._themeObserver = null;
    }
  }

  _renderShell() {
    this.innerHTML = `
      <div class="wn-em-card">
        <div class="wn-em-head">
          <div>
            <div class="wn-em-title">2D Quasi-TEM Field Solver &amp; 1D Telegrapher FDTD (Rust/WASM)</div>
            <div class="wn-em-sub"><code>thunderscope-em-wasm</code> (64 KB WASM) · 2D graded-mesh Laplace + 1D Telegrapher FDTD</div>
          </div>
          <div class="wn-em-badge" data-solve-ms>Loading WASM…</div>
        </div>

        <div class="wn-em-toolbar">
          <button type="button" data-preset="fe50" class="wn-em-btn">FE_50Z (50 Ω F.Cu)</button>
          <button type="button" data-preset="fe100" class="wn-em-btn">FE_100Z_Diff (100 Ω F.Cu)</button>
          <button type="button" data-preset="pcie" class="wn-em-btn">PCIe Gen3 (85 Ω In3.Cu)</button>
          <button type="button" data-play class="wn-em-btn is-active" style="margin-left:auto;">❚❚ Pause Wave</button>
          <button type="button" data-excite class="wn-em-btn">Source: Pulse</button>
          <button type="button" data-modulate class="wn-em-btn is-active">Cross-Section: Live Wave</button>
          <button type="button" data-void-demo class="wn-em-btn wn-em-btn-void">Toggle 0.9 mm Split Void</button>
        </div>

        <div class="wn-em-wave-pane">
          <div class="wn-em-pane-head">
            <strong>Transmission Line Wave V(s, t) &amp; Return-Plane Reflection</strong>
            <span data-wave-sub>Click or drag along the trace to move the cross-section cut plane</span>
          </div>
          <canvas data-wave-canvas width="960" height="230"></canvas>
        </div>

        <div class="wn-em-plots">
          <div class="wn-em-pane">
            <div class="wn-em-pane-head">
              <strong>2D Cross-Section |E(x, z, t)| at Cut Plane</strong>
              <span data-cross-sub></span>
            </div>
            <canvas data-em-canvas width="512" height="256"></canvas>
          </div>
          <div class="wn-em-pane">
            <div class="wn-em-pane-head">
              <strong>1D Telegrapher FDTD TDR (35 ps Edge)</strong>
              <span data-tdr-sub></span>
            </div>
            <canvas data-tdr-canvas width="512" height="256"></canvas>
          </div>
        </div>

        <div class="wn-em-readout" data-readout></div>

        <div class="wn-em-controls">
          <label class="wn-em-ctrl">
            <span>Trace Width W: <strong data-lbl="w"></strong></span>
            <input type="range" data-inp="w" min="0.08" max="0.40" step="0.002" />
          </label>
          <label class="wn-em-ctrl" data-gap-wrap>
            <span>Diff-Pair Gap S: <strong data-lbl="gap"></strong></span>
            <input type="range" data-inp="gap" min="0.08" max="0.35" step="0.002" />
          </label>
          <label class="wn-em-ctrl">
            <span>Dielectric Height h: <strong data-lbl="h"></strong></span>
            <input type="range" data-inp="h" min="0.06" max="0.25" step="0.002" />
          </label>
          <label class="wn-em-ctrl">
            <span>Dielectric Dk (ε<sub>r</sub>): <strong data-lbl="dk"></strong></span>
            <input type="range" data-inp="dk" min="2.20" max="5.00" step="0.02" />
          </label>
          <label class="wn-em-ctrl">
            <span>Ref-Plane Split Void: <strong data-lbl="voidW"></strong></span>
            <input type="range" data-inp="voidW" min="0.00" max="1.20" step="0.02" />
          </label>
          <label class="wn-em-check">
            <input type="checkbox" data-inp="maskOn" />
            <span>15.2 µm LPI Solder Mask (Dk 3.5)</span>
          </label>
        </div>

        <div class="wn-em-notice">
          <strong>Reference only:</strong> Demonstrates feeding <code>KiCadFabView</code> stackup and copper slices into a 2D Quasi-TEM Laplace solver and 1D Telegrapher FDTD wave engine. Production sign-off requires modeling fab tolerances, etch factor, dielectric dispersion, conductor roughness, and 3D launch/via geometry.
        </div>
      </div>
    `;

    for (const btn of this.querySelectorAll("[data-preset]")) {
      btn.addEventListener("click", () => {
        const key = btn.getAttribute("data-preset");
        this._state = { ...PRESETS[key] };
        this._syncControls();
        this._solveAndDraw();
      });
    }

    const playBtn = this.querySelector("[data-play]");
    if (playBtn) {
      playBtn.addEventListener("click", () => {
        this._playing = !this._playing;
        playBtn.textContent = this._playing ? "❚❚ Pause Wave" : "▶ Play Wave";
        playBtn.classList.toggle("is-active", this._playing);
      });
    }

    const exciteBtn = this.querySelector("[data-excite]");
    if (exciteBtn) {
      exciteBtn.addEventListener("click", () => {
        this._exciteMode = this._exciteMode === 0 ? 1 : 0;
        exciteBtn.textContent = this._exciteMode === 0 ? "Source: Pulse" : "Source: 35 ps Step";
        if (this._wasm) this._wasm.wave_reset(this._exciteMode);
      });
    }

    const modBtn = this.querySelector("[data-modulate]");
    if (modBtn) {
      modBtn.addEventListener("click", () => {
        this._modulateCross = !this._modulateCross;
        modBtn.textContent = this._modulateCross ? "Cross-Section: Live Wave" : "Cross-Section: Static 1 V";
        modBtn.classList.toggle("is-active", this._modulateCross);
        this._drawStaticAndLive();
      });
    }

    const voidBtn = this.querySelector("[data-void-demo]");
    if (voidBtn) {
      voidBtn.addEventListener("click", () => {
        this._state.voidW = this._state.voidW > 0.05 ? 0.0 : 0.90;
        this._syncControls();
        this._solveAndDraw();
        if (this._wasm) this._wasm.wave_reset(this._exciteMode);
      });
    }

    for (const inp of this.querySelectorAll("[data-inp]")) {
      const key = inp.getAttribute("data-inp");
      inp.addEventListener("input", () => {
        if (inp.type === "checkbox") this._state[key] = inp.checked;
        else this._state[key] = parseFloat(inp.value);
        this._syncControls();
        this._solveAndDraw();
      });
    }

    // Drag/click on the 3D wave canvas to move the cross-section cut plane s0
    const waveCanvas = this.querySelector("[data-wave-canvas]");
    if (waveCanvas) {
      const updateCut = (ev) => {
        const rect = waveCanvas.getBoundingClientRect();
        const xNorm = (ev.clientX - rect.left) / Math.max(1, rect.width);
        // Trace spans roughly x in [0.08, 0.92] of canvas width
        this._cutFrac = Math.max(0.04, Math.min(0.96, (xNorm - 0.08) / 0.84));
        if (!this._playing) this._drawStaticAndLive();
      };
      waveCanvas.addEventListener("pointerdown", (ev) => {
        this._draggingCut = true;
        waveCanvas.setPointerCapture(ev.pointerId);
        updateCut(ev);
      });
      waveCanvas.addEventListener("pointermove", (ev) => {
        if (this._draggingCut) updateCut(ev);
      });
      waveCanvas.addEventListener("pointerup", () => {
        this._draggingCut = false;
      });
    }

    this._syncControls();
  }

  _syncControls() {
    const s = this._state;
    const setVal = (k, val) => {
      const el = this.querySelector(`[data-inp="${k}"]`);
      if (!el) return;
      if (el.type === "checkbox") el.checked = Boolean(val);
      else el.value = String(val);
    };
    const setLbl = (k, text) => {
      const el = this.querySelector(`[data-lbl="${k}"]`);
      if (el) el.textContent = text;
    };
    setVal("w", s.w);
    setVal("gap", s.gap);
    setVal("h", s.h);
    setVal("dk", s.dk);
    setVal("voidW", s.voidW);
    setVal("maskOn", s.maskOn);

    setLbl("w", `${(s.w * 1000).toFixed(1)} µm (${s.w.toFixed(3)} mm)`);
    setLbl("gap", `${(s.gap * 1000).toFixed(1)} µm`);
    setLbl("h", `${(s.h * 1000).toFixed(1)} µm`);
    setLbl("dk", s.dk.toFixed(2));
    setLbl("voidW", s.voidW < 0.01 ? "None (intact)" : `${s.voidW.toFixed(2)} mm`);

    for (const btn of this.querySelectorAll("[data-preset]")) {
      btn.classList.toggle("is-active", btn.getAttribute("data-preset") === s.key);
    }

    const gapWrap = this.querySelector("[data-gap-wrap]");
    if (gapWrap) gapWrap.style.opacity = s.mode === 0 ? "0.4" : "1.0";

    const maskInp = this.querySelector('[data-inp="maskOn"]');
    if (maskInp) maskInp.disabled = s.mode === 2;
  }

  async _loadWasm() {
    const badge = this.querySelector("[data-solve-ms]");
    const url = this.getAttribute("wasm") || "../assets/wasm/thunderscope_em_wasm.wasm";
    try {
      const resp = await fetch(url);
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const bytes = await resp.arrayBuffer();
      const { instance } = await WebAssembly.instantiate(bytes, {});
      this._wasm = instance.exports;
      this._solveAndDraw();
      this._wasm.wave_reset(this._exciteMode);
      this._startAnimLoop();
    } catch (err) {
      if (badge) badge.textContent = `WASM load error: ${err.message}`;
    }
  }

  _startAnimLoop() {
    if (this._rafId !== null) cancelAnimationFrame(this._rafId);
    const tick = () => {
      this._rafId = requestAnimationFrame(tick);
      if (!this._wasm || !this._lastResult) return;
      if (this._playing) {
        // Advance ~1.4 ps per animation frame (~60 fps -> smooth 4-second transit + reflection)
        this._waveTimePs = this._wasm.wave_step(5);
        this._drawLiveFrame();
      }
    };
    this._rafId = requestAnimationFrame(tick);
  }

  _solveAndDraw() {
    if (!this._wasm) return;
    const ex = this._wasm;
    const s = this._state;
    const maskT = s.mode === 2 || !s.maskOn ? 0.0 : s.maskT;

    const t0 = performance.now();
    ex.solve_cross_section(
      s.mode,
      s.w,
      s.gap,
      s.h,
      s.dk,
      s.hUpper,
      s.dkUpper,
      s.cuT,
      maskT,
      s.maskDk,
      s.cpGap,
      s.voidW
    );
    const elapsedMs = performance.now() - t0;

    const mem = ex.memory.buffer;
    const metrics = Array.from(new Float64Array(mem, ex.metrics_ptr(), 12));
    const hw = ex.heatmap_width();
    const hh = ex.heatmap_height();
    const emag = new Float32Array(mem, ex.emag_ptr(), hw * hh).slice();
    const nTdr = ex.tdr_len();
    const tdrT = new Float32Array(mem, ex.tdr_time_ptr(), nTdr).slice();
    const tdrOk = new Float32Array(mem, ex.tdr_intact_ptr(), nTdr).slice();
    const tdrVoid = new Float32Array(mem, ex.tdr_void_ptr(), nTdr).slice();

    // Precompute robust 96th-percentile |E| normalization once per 2D solve
    const vals = [];
    for (let i = 0; i < emag.length; i++) {
      if (emag[i] > 0) vals.push(emag[i]);
    }
    vals.sort((a, b) => a - b);
    const emagScale = vals.length ? vals[Math.floor(vals.length * 0.96)] : 1.0;

    this._lastResult = { elapsedMs, metrics, hw, hh, emag, emagScale, tdrT, tdrOk, tdrVoid };
    this._updateReadout();
    this._drawLiveFrame();
  }

  _updateReadout() {
    if (!this._lastResult) return;
    const { elapsedMs, metrics } = this._lastResult;
    const s = this._state;
    const [zPrim, zOdd, zEven, zCm, epsEff, vp, cPf, lNh, hjZ0, iters, zIntact, zPeak] = metrics;

    const badge = this.querySelector("[data-solve-ms]");
    if (badge) badge.textContent = `2D FVM: ${elapsedMs.toFixed(1)} ms (${Math.round(iters)} iter) · 1D FDTD`;

    const tdrSub = this.querySelector("[data-tdr-sub]");
    if (tdrSub) {
      tdrSub.textContent =
        s.voidW > 0.01
          ? `Peak ${zPeak.toFixed(1)} Ω (+${(zPeak - zIntact).toFixed(1)} Ω)`
          : `Flat ${zIntact.toFixed(1)} Ω`;
    }

    const readout = this.querySelector("[data-readout]");
    if (readout) {
      const cards =
        s.mode === 0
          ? [
              ["Z₀ (2D FVM)", `${zPrim.toFixed(2)} Ω`, "var(--mk-accent-bright)"],
              ["Hammerstad-Jensen", `${hjZ0.toFixed(2)} Ω (bare)`, "var(--mk-text-dim)"],
              ["ε_eff", epsEff.toFixed(3), "var(--mk-success)"],
              ["v_p", `${(vp / 1e8).toFixed(3)}×10⁸ m/s`, "var(--mk-warning)"],
              ["C / L", `${cPf.toFixed(1)} pF/m · ${lNh.toFixed(0)} nH/m`, "var(--mk-text)"],
            ]
          : [
              ["Z_diff (2·Z_odd)", `${zPrim.toFixed(2)} Ω`, "var(--mk-accent-bright)"],
              ["Z_odd / Z_even", `${zOdd.toFixed(1)} / ${zEven.toFixed(1)} Ω`, "var(--mk-accent)"],
              ["Z_cm (Z_even/2)", `${zCm.toFixed(2)} Ω`, "var(--mk-text-dim)"],
              ["ε_eff (odd)", epsEff.toFixed(3), "var(--mk-success)"],
              ["v_p", `${(vp / 1e8).toFixed(3)}×10⁸ m/s`, "var(--mk-warning)"],
            ];
      readout.innerHTML = cards
        .map(
          ([k, v, col]) =>
            `<div class="wn-em-metric">
              <div class="wn-em-metric-k">${k}</div>
              <div class="wn-em-metric-v" style="color:${col};">${v}</div>
            </div>`
        )
        .join("");
    }
  }

  _drawStaticAndLive() {
    this._updateReadout();
    this._drawLiveFrame();
  }

  _drawLiveFrame() {
    if (!this._wasm || !this._lastResult) return;
    const ex = this._wasm;
    const pal = themePalette();
    const s = this._state;
    const { metrics, hw, hh, emag, emagScale, tdrT, tdrOk, tdrVoid } = this._lastResult;

    const mem = ex.memory.buffer;
    const nWave = ex.wave_len();
    const waveV = new Float32Array(mem, ex.wave_v_ptr(), nWave);
    const waveZ = new Float32Array(mem, ex.wave_z_ptr(), nWave);

    const cutIdx = Math.max(0, Math.min(nWave - 1, Math.round(this._cutFrac * (nWave - 1))));
    const cutSmm = (cutIdx / (nWave - 1)) * 24.0;
    const cutV = waveV[cutIdx];

    const waveSub = this.querySelector("[data-wave-sub]");
    if (waveSub) {
      waveSub.textContent = `t = ${this._waveTimePs.toFixed(0)} ps  ·  Cut plane s = ${cutSmm.toFixed(1)} mm  ·  V(s,t) = ${cutV >= 0 ? "+" : ""}${cutV.toFixed(2)} V (drag to move cut)`;
    }

    const crossSub = this.querySelector("[data-cross-sub]");
    if (crossSub) {
      const zLabel = s.mode === 0 ? `Z₀=${metrics[0].toFixed(1)} Ω` : `Z_diff=${metrics[0].toFixed(1)} Ω`;
      crossSub.textContent = this._modulateCross
        ? `${zLabel} · |V|=${Math.abs(cutV).toFixed(2)} V`
        : `${zLabel} · Static 1.00 V`;
    }

    const ampFactor = this._modulateCross ? Math.max(0.06, Math.min(1.4, Math.abs(cutV))) : 1.0;

    this._draw3dWaveStrip(waveV, waveZ, cutIdx, pal);
    this._drawHeatmap(hw, hh, emag, emagScale, ampFactor, cutV, pal);
    this._drawTdr(tdrT, tdrOk, tdrVoid, s.mode === 0 ? 50 : s.mode === 2 ? 85 : 100, pal);
  }

  _draw3dWaveStrip(waveV, waveZ, cutIdx, pal) {
    const canvas = this.querySelector("[data-wave-canvas]");
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    const W = canvas.width;
    const H = canvas.height;
    const n = waveV.length;
    const s = this._state;
    const hasVoid = s.voidW > 0.01;
    const isDiff = s.mode === 1 || s.mode === 2;

    ctx.fillStyle = pal.bg;
    ctx.fillRect(0, 0, W, H);

    // Subtle background perspective grid
    ctx.strokeStyle = pal.grid;
    ctx.lineWidth = 1;
    for (let g = 0; g <= 8; g++) {
      const x = 60 + (g / 8) * (W - 120);
      ctx.beginPath();
      ctx.moveTo(x, 26);
      ctx.lineTo(x, H - 24);
      ctx.stroke();
    }

    // 2.5D tilted PCB geometry projection:
    //   s in [0..1] runs left->right (x0 -> x1) with slight isometric skew for depth
    const x0 = 76;
    const x1 = W - 76;
    const spanX = x1 - x0;
    const gndY = 178; // In1.Cu reference plane baseline
    const traceY = 124; // F.Cu / In3.Cu signal trace plane
    const skewX = 24;
    const skewY = -16;

    const sx = (idx) => x0 + (idx / (n - 1)) * spanX;

    // Detect void span indices from waveZ
    const zBase = waveZ[0];
    let voidI0 = -1, voidI1 = -1;
    if (hasVoid) {
      for (let i = 0; i < n; i++) {
        if (Math.abs(waveZ[i] - zBase) > 1.0) {
          if (voidI0 < 0) voidI0 = i;
          voidI1 = i;
        }
      }
    }

    // 1. Lower In1.Cu GND reference plane (with literal physical split void cutout!)
    const drawGndSlab = (iA, iB) => {
      const xa = sx(iA), xb = sx(iB);
      ctx.fillStyle = pal.isLight ? "rgba(154,96,8,0.28)" : "rgba(217,140,30,0.28)";
      ctx.strokeStyle = pal.warning;
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(xa - skewX, gndY - skewY);
      ctx.lineTo(xb - skewX, gndY - skewY);
      ctx.lineTo(xb + skewX, gndY + skewY);
      ctx.lineTo(xa + skewX, gndY + skewY);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
    };

    if (voidI0 > 0 && voidI1 > voidI0) {
      drawGndSlab(0, voidI0);
      drawGndSlab(voidI1, n - 1);
      // Highlight split-plane void opening
      const vx0 = sx(voidI0), vx1 = sx(voidI1);
      ctx.fillStyle = pal.isLight ? "rgba(180,44,54,0.12)" : "rgba(255,90,101,0.14)";
      ctx.strokeStyle = pal.error;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.moveTo(vx0 - skewX, gndY - skewY);
      ctx.lineTo(vx1 - skewX, gndY - skewY);
      ctx.lineTo(vx1 + skewX, gndY + skewY);
      ctx.lineTo(vx0 + skewX, gndY + skewY);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.font = `700 11px ${pal.font}`;
      ctx.fillStyle = pal.error;
      const voidLabel = s.mode === 2 ? "REF-PLANE SPLIT VOID" : "IN1.CU SPLIT VOID";
      ctx.fillText(voidLabel, 0.5 * (vx0 + vx1) - 62, gndY + 32);
    } else {
      drawGndSlab(0, n - 1);
    }

    // 2. Glowing E_z(s, t) electric-field vertical curtain between In1.Cu GND and F.Cu trace!
    const barW = spanX / (n - 1) + 1.2;
    for (let i = 0; i < n; i++) {
      const v = waveV[i];
      const av = Math.abs(v);
      if (av < 0.015) continue;
      const x = sx(i);
      const norm = Math.pow(Math.min(1, av / 1.15), 0.7);
      const [r, g, b] = heatmapRgb(norm, pal.isLight);
      const alpha = Math.min(0.92, 0.18 + 0.78 * norm);
      ctx.fillStyle = `rgba(${r},${g},${b},${alpha.toFixed(2)})`;
      ctx.fillRect(x - barW * 0.5, traceY, barW, gndY - traceY);

      // Vertical E-field vector ticks every 4 cells
      if (i % 4 === 0 && av > 0.08) {
        ctx.strokeStyle = v >= 0 ? pal.accentBright : pal.error;
        ctx.lineWidth = 1.2;
        ctx.beginPath();
        ctx.moveTo(x, traceY + 4);
        ctx.lineTo(x, gndY - 4);
        ctx.stroke();
      }
    }

    // 3. Signal copper trace strip(s) on F.Cu / In3.Cu
    const drawTrace = (yOff, color) => {
      ctx.fillStyle = color;
      ctx.fillRect(x0, traceY + yOff - 3, spanX, 6);
    };
    if (isDiff) {
      drawTrace(-5, pal.error);
      drawTrace(+5, pal.accent);
    } else {
      drawTrace(0, pal.error);
    }

    // 4. Elevated 3D wave amplitude ribbon V(s, t) floating directly above the trace
    ctx.strokeStyle = pal.accentBright;
    ctx.lineWidth = 2.6;
    ctx.beginPath();
    for (let i = 0; i < n; i++) {
      const x = sx(i);
      const y = traceY - 12 - waveV[i] * 78;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Soft glowing fill under the wave ribbon
    ctx.fillStyle = pal.isLight ? "rgba(0,102,166,0.14)" : "rgba(10,173,255,0.16)";
    ctx.beginPath();
    ctx.moveTo(sx(0), traceY - 12);
    for (let i = 0; i < n; i++) {
      ctx.lineTo(sx(i), traceY - 12 - waveV[i] * 78);
    }
    ctx.lineTo(sx(n - 1), traceY - 12);
    ctx.closePath();
    ctx.fill();

    // 5. Interactive Cut-Plane slice frame at cutIdx
    const cx = sx(cutIdx);
    ctx.strokeStyle = pal.success;
    ctx.lineWidth = 2;
    ctx.setLineDash([5, 3]);
    ctx.beginPath();
    ctx.moveTo(cx, 18);
    ctx.lineTo(cx, H - 18);
    ctx.stroke();
    ctx.setLineDash([]);

    // Live dot at V(s0, t)
    const cy = traceY - 12 - waveV[cutIdx] * 78;
    ctx.fillStyle = pal.success;
    ctx.beginPath();
    ctx.arc(cx, cy, 5, 0, Math.PI * 2);
    ctx.fill();

    // Port & layer labels in KiCad Stroke
    ctx.font = `400 11.5px ${pal.font}`;
    ctx.fillStyle = pal.textDim;
    const zLoadLabel = `${(s.mode === 2 ? 85 : s.mode === 1 ? 100 : 50)} Ω LOAD`;
    const gndLabel = s.mode === 2 ? "IN2/IN4.CU GND" : "IN1.CU GND";
    ctx.fillText("PORT 1 (SRC)", 10, traceY + 4);
    ctx.fillText(zLoadLabel, x1 + 8, traceY + 4);
    ctx.fillText(gndLabel, 10, gndY + 4);
    ctx.fillStyle = pal.success;
    ctx.fillText(`CUT s=${((cutIdx / (n - 1)) * 24.0).toFixed(1)}mm`, Math.min(W - 120, Math.max(76, cx + 6)), 32);
    ctx.fillStyle = pal.textDim;
    ctx.fillText("0 mm", x0, H - 6);
    ctx.fillText("12 mm", 0.5 * (x0 + x1) - 18, H - 6);
    ctx.fillText("24 mm", x1 - 36, H - 6);
  }

  _drawHeatmap(hw, hh, emag, emagScale, ampFactor, cutV, pal) {
    const canvas = this.querySelector("[data-em-canvas]");
    if (!canvas) return;
    const ctx = canvas.getContext("2d");

    const off = document.createElement("canvas");
    off.width = hw;
    off.height = hh;
    const octx = off.getContext("2d");
    const img = octx.createImageData(hw, hh);

    for (let y = 0; y < hh; y++) {
      const srcY = hh - 1 - y;
      for (let x = 0; x < hw; x++) {
        const v = emag[srcY * hw + x];
        const p = (y * hw + x) * 4;
        if (v < 0) {
          const code = Math.round(-v);
          if (code === 1) {
            img.data[p] = pal.isLight ? 196 : 255;
            img.data[p + 1] = pal.isLight ? 44 : 90;
            img.data[p + 2] = pal.isLight ? 54 : 101;
          } else if (code === 2) {
            img.data[p] = pal.isLight ? 0 : 10;
            img.data[p + 1] = pal.isLight ? 102 : 173;
            img.data[p + 2] = pal.isLight ? 166 : 255;
          } else {
            img.data[p] = pal.isLight ? 154 : 217;
            img.data[p + 1] = pal.isLight ? 96 : 140;
            img.data[p + 2] = pal.isLight ? 8 : 30;
          }
          img.data[p + 3] = 255;
        } else {
          const scaled = (v * ampFactor) / Math.max(1e-6, emagScale);
          const norm = Math.pow(Math.min(1, scaled), 0.62);
          const [r, g, b] = heatmapRgb(norm, pal.isLight);
          img.data[p] = r;
          img.data[p + 1] = g;
          img.data[p + 2] = b;
          img.data[p + 3] = 255;
        }
      }
    }
    octx.putImageData(img, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(off, 0, 0, canvas.width, canvas.height);

    // Legend strip in KiCad Stroke font
    ctx.font = `400 12px ${pal.font}`;
    ctx.fillStyle = pal.isLight ? "rgba(248,251,254,0.88)" : "rgba(4,11,19,0.86)";
    ctx.fillRect(8, 8, 250, 24);
    ctx.strokeStyle = pal.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(8, 8, 250, 24);
    ctx.fillStyle = pal.error;
    ctx.fillText("■ +V", 14, 24);
    ctx.fillStyle = pal.accent;
    ctx.fillText("■ -V", 62, 24);
    ctx.fillStyle = pal.warning;
    ctx.fillText("■ GND", 110, 24);
    ctx.fillStyle = pal.success;
    ctx.fillText(this._modulateCross ? `V=${cutV.toFixed(2)}V` : "|E| 1V", 174, 24);
  }

  _drawTdr(tArr, zOk, zVoid, nominalZ, pal) {
    const canvas = this.querySelector("[data-tdr-canvas]");
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    const W = canvas.width;
    const H = canvas.height;
    ctx.fillStyle = pal.bg;
    ctx.fillRect(0, 0, W, H);

    const padL = 46, padR = 16, padT = 18, padB = 30;
    const pw = W - padL - padR;
    const ph = H - padT - padB;

    const ymin = Math.max(20, nominalZ - 25);
    const ymax = nominalZ + 65;
    const tmax = tArr[tArr.length - 1] || 360;

    const mx = (t) => padL + (t / tmax) * pw;
    const my = (z) => padT + ph - (Math.max(ymin, Math.min(ymax, z)) - ymin) / (ymax - ymin) * ph;

    ctx.strokeStyle = pal.grid;
    ctx.lineWidth = 1;
    ctx.font = `400 11.5px ${pal.font}`;
    ctx.fillStyle = pal.textDim;
    for (let z = Math.ceil(ymin / 10) * 10; z <= ymax; z += 15) {
      const y = my(z);
      ctx.beginPath();
      ctx.moveTo(padL, y);
      ctx.lineTo(padL + pw, y);
      ctx.stroke();
      ctx.fillText(`${z}`, 8, y + 4);
    }

    const drawCurve = (arr, color) => {
      ctx.strokeStyle = color;
      ctx.lineWidth = 2.4;
      ctx.beginPath();
      for (let i = 0; i < arr.length; i++) {
        const x = mx(tArr[i]);
        const y = my(arr[i]);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
    };

    drawCurve(zVoid, pal.error);
    drawCurve(zOk, pal.success);

    // Synchronized live time cursor matching the wave propagation clock
    const txNow = mx(Math.min(tmax, this._waveTimePs));
    ctx.strokeStyle = pal.accentBright;
    ctx.lineWidth = 1.5;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(txNow, padT);
    ctx.lineTo(txNow, padT + ph);
    ctx.stroke();
    ctx.setLineDash([]);

    ctx.strokeStyle = pal.border;
    ctx.lineWidth = 1;
    ctx.strokeRect(padL, padT, pw, ph);

    ctx.fillStyle = pal.textDim;
    ctx.fillText("0 ps", padL, H - 10);
    ctx.fillText(`${Math.round(tmax / 2)} ps`, padL + pw / 2 - 22, H - 10);
    ctx.fillText(`${Math.round(tmax)} ps`, padL + pw - 38, H - 10);
    ctx.fillStyle = pal.success;
    ctx.fillText("— Intact", padL + 10, padT + 15);
    ctx.fillStyle = pal.error;
    ctx.fillText("— With Split Void", padL + 92, padT + 15);
  }
}

if (!customElements.get("wn-em-solver")) {
  customElements.define("wn-em-solver", WnEmSolver);
}
