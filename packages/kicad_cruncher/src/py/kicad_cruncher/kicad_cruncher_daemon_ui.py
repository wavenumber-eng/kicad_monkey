# ruff: noqa: E501
"""KiCad-dark-contrast floating Control Panel + live ANSI streaming terminal UI."""

from __future__ import annotations


def tool_center_html() -> str:
    """Return the self-contained floating KiCad Monkey Control Panel HTML."""
    return """<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>KiCad Monkey</title>
  <link rel="icon" type="image/png" href="/icon.png">
  <style>
    @font-face {
      font-family: 'KiCad Stroke';
      src: url('/fonts/kicad-stroke.woff2') format('woff2');
      font-weight: 400;
      font-style: normal;
      font-display: swap;
    }
    @font-face {
      font-family: 'KiCad Stroke';
      src: url('/fonts/kicad-stroke-bold.woff2') format('woff2');
      font-weight: 700;
      font-style: normal;
      font-display: swap;
    }

    /* KiCad dark-mode contrast with square 0px docs styling & phosphor-blue accent */
    :root,
    :root[data-theme="dark"] {
      --km-bg: #1b1d21;
      --km-panel: #22252a;
      --km-panel-raised: #292d33;
      --km-input: #17191d;
      --km-border: #343942;
      --km-border-subtle: #2b3038;
      --km-accent: #0aadff;
      --km-accent-bright: #5cc8ff;
      --km-accent-dim: #0c4d73;
      --km-text: #dce3ec;
      --km-text-dim: #8d97a5;
      --km-success: #5ce082;
      --km-warning: #f0b84c;
      --km-error: #f0606b;
      --km-term-bg: #121418;
      --km-term-fg: #d6dde7;
      --km-btn-hover: #303640;
      --km-stroke: 'KiCad Stroke', "Cascadia Mono", Consolas, ui-monospace, monospace;
      --km-mono: "Cascadia Mono", Consolas, "SFMono-Regular", ui-monospace, monospace;
    }

    /* KiCad light-mode contrast aligned with kicad-monkey-docs.css blueprint light theme */
    :root[data-theme="light"] {
      --km-bg: #eceff3;
      --km-panel: #e2e7ee;
      --km-panel-raised: #f6f8fa;
      --km-input: #ffffff;
      --km-border: #c2cbd6;
      --km-border-subtle: #d4dbe4;
      --km-accent: #0066a6;
      --km-accent-bright: #004c7d;
      --km-accent-dim: #0066a6;
      --km-text: #1c2633;
      --km-text-dim: #536273;
      --km-success: #1f6f43;
      --km-warning: #9a6008;
      --km-error: #b42c36;
      --km-term-bg: #1a2029;
      --km-term-fg: #dde5ef;
      --km-btn-hover: #dce4ee;
    }

    * { box-sizing: border-box; border-radius: 0 !important; }
    html, body { height: 100%; margin: 0; }
    body {
      display: flex;
      flex-direction: column;
      background: var(--km-bg);
      color: var(--km-text);
      font-family: var(--km-stroke);
      font-size: 13px;
      line-height: 1.45;
      letter-spacing: 0.015em;
    }

    /* Header bar */
    header {
      flex: 0 0 auto;
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 9px 12px;
      background: var(--km-panel);
      border-bottom: 1px solid var(--km-border);
      border-top: 2px solid var(--km-accent);
    }
    .brand-icon {
      width: 28px;
      height: 28px;
      flex: 0 0 auto;
      background: transparent;
      border: none;
      padding: 0;
    }
    .brand-meta {
      flex: 1 1 auto;
      min-width: 0;
    }
    .brand-meta h1 {
      margin: 0;
      font-size: 14px;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.09em;
      color: var(--km-text);
      line-height: 1.15;
    }
    .brand-sub {
      font-family: var(--km-mono);
      font-size: 10.5px;
      color: var(--km-text-dim);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .status-badge {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 4px 8px;
      border: 1px solid var(--km-border);
      background: var(--km-input);
      font-family: var(--km-mono);
      font-size: 10.5px;
      text-transform: uppercase;
      letter-spacing: 0.05em;
      color: var(--km-text-dim);
      white-space: nowrap;
      flex: 0 0 auto;
    }
    .status-badge.ok {
      border-color: var(--km-success);
      color: var(--km-success);
    }
    .status-badge.warn {
      border-color: var(--km-warning);
      color: var(--km-warning);
    }
    .dot {
      width: 7px;
      height: 7px;
      background: currentColor;
      flex: 0 0 auto;
    }

    /* Square tab-group navigation */
    .tab-bar {
      flex: 0 0 auto;
      display: flex;
      align-items: stretch;
      gap: 0;
      background: var(--km-panel);
      border-bottom: 1px solid var(--km-border);
      padding: 0 12px;
      overflow-x: auto;
    }
    .tab-btn {
      appearance: none;
      border: none;
      border-bottom: 2px solid transparent;
      border-right: 1px solid var(--km-border-subtle);
      background: transparent;
      color: var(--km-text-dim);
      font-family: var(--km-stroke);
      font-size: 11.5px;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.09em;
      padding: 8px 14px;
      cursor: pointer;
      white-space: nowrap;
      transition: color 110ms ease, border-color 110ms ease, background 110ms ease;
    }
    .tab-btn:first-child {
      border-left: 1px solid var(--km-border-subtle);
    }
    .tab-btn:hover {
      color: var(--km-text);
      background: var(--km-panel-raised);
    }
    .tab-btn[aria-selected="true"] {
      color: var(--km-accent-bright);
      background: var(--km-bg);
      border-bottom-color: var(--km-accent);
    }
    .tab-panel {
      flex: 0 0 auto;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    /* Main vertical stack */
    main {
      flex: 1 1 auto;
      min-height: 0;
      display: flex;
      flex-direction: column;
      gap: 10px;
      padding: 10px 12px 12px;
    }

    /* Session info strip */
    .session-strip {
      flex: 0 0 auto;
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--km-panel);
      border: 1px solid var(--km-border);
      font-family: var(--km-mono);
      font-size: 11px;
    }
    .session-board {
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      color: var(--km-text);
    }
    .session-board .lbl {
      font-family: var(--km-stroke);
      color: var(--km-text-dim);
      text-transform: uppercase;
      font-size: 10.5px;
      letter-spacing: 0.08em;
      margin-right: 6px;
    }

    /* Quick Actions card */
    .panel-box {
      flex: 0 0 auto;
      background: var(--km-panel);
      border: 1px solid var(--km-border);
    }
    .box-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--km-panel-raised);
      border-bottom: 1px solid var(--km-border);
    }
    .box-title {
      margin: 0;
      font-size: 11.5px;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.1em;
      color: var(--km-accent-bright);
    }
    .box-body {
      padding: 10px;
      display: grid;
      gap: 10px;
    }

    .action-item {
      display: grid;
      gap: 8px;
      padding: 10px;
      background: var(--km-input);
      border: 1px solid var(--km-border);
      border-left: 3px solid var(--km-accent);
    }
    .action-top {
      display: flex;
      align-items: baseline;
      justify-content: space-between;
      gap: 8px;
    }
    .action-name {
      font-size: 13px;
      font-weight: 700;
      color: var(--km-text);
      text-transform: uppercase;
      letter-spacing: 0.07em;
    }
    .action-desc {
      margin: 0;
      font-family: var(--km-mono);
      font-size: 11px;
      color: var(--km-text-dim);
    }
    .btn-row {
      display: grid;
      grid-template-columns: 1fr;
      gap: 8px;
    }

    /* Square technical buttons */
    button {
      appearance: none;
      border: 1px solid var(--km-border);
      background: var(--km-panel-raised);
      color: var(--km-text);
      font-family: var(--km-stroke);
      font-size: 12px;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.07em;
      padding: 8px 10px;
      cursor: pointer;
      transition: border-color 110ms ease, background 110ms ease, color 110ms ease;
    }
    button:hover:not(:disabled) {
      border-color: var(--km-accent);
      color: var(--km-accent-bright);
      background: var(--km-btn-hover);
    }
    button.primary {
      background: var(--km-accent-dim);
      border-color: var(--km-accent);
      color: #ffffff;
    }
    button.primary:hover:not(:disabled) {
      background: var(--km-accent);
      color: #111418;
    }
    button.mini {
      font-family: var(--km-mono);
      padding: 3px 7px;
      font-size: 10px;
      font-weight: 600;
    }
    button:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    /* Live stage & square progress bar */
    .progress-wrap {
      display: grid;
      gap: 4px;
    }
    .progress-meta {
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-family: var(--km-mono);
      font-size: 10.5px;
      color: var(--km-text-dim);
    }
    .progress-stage {
      color: var(--km-accent-bright);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .progress-track {
      height: 5px;
      width: 100%;
      background: var(--km-panel);
      border: 1px solid var(--km-border);
      overflow: hidden;
    }
    .progress-fill {
      height: 100%;
      width: 0%;
      background: var(--km-accent);
      transition: width 160ms linear;
    }
    .progress-fill.done { background: var(--km-success); }
    .progress-fill.err { background: var(--km-error); }

    /* Live ANSI Terminal */
    .terminal-box {
      flex: 1 1 auto;
      min-height: 220px;
      display: flex;
      flex-direction: column;
      background: var(--km-panel);
      border: 1px solid var(--km-border);
    }
    .term-controls {
      display: flex;
      align-items: center;
      gap: 6px;
    }
    .term-state {
      font-family: var(--km-mono);
      font-size: 10px;
      padding: 2px 6px;
      border: 1px solid var(--km-border);
      background: var(--km-input);
      color: var(--km-text-dim);
      text-transform: uppercase;
      letter-spacing: 0.06em;
    }
    .term-state.running { border-color: var(--km-accent); color: var(--km-accent-bright); }
    .term-state.ok { border-color: var(--km-success); color: var(--km-success); }
    .term-state.err { border-color: var(--km-error); color: var(--km-error); }

    #terminal {
      flex: 1 1 auto;
      min-height: 0;
      overflow-y: auto;
      overflow-x: auto;
      padding: 10px;
      margin: 0;
      background: var(--km-term-bg);
      color: var(--km-term-fg);
      font-family: var(--km-mono);
      font-size: 11.5px;
      line-height: 1.45;
      white-space: pre-wrap;
      word-break: break-word;
      user-select: text;
    }
    .term-line { min-height: 1.45em; }
    .ansi-bold { font-weight: 700; }
    .ansi-dim { opacity: 0.62; }
    .ansi-italic { font-style: italic; }
    .ansi-underline { text-decoration: underline; }
    .hidden { display: none !important; }
  </style>
</head>
<body>
  <header>
    <img class="brand-icon" id="brand-icon" src="/icon.png" alt="KiCad Monkey">
    <div class="brand-meta">
      <h1>KiCad Monkey</h1>
      <div class="brand-sub" id="daemon-version">Connecting to local daemon...</div>
    </div>
    <span class="status-badge" id="kicad-status"><span class="dot"></span>Checking</span>
  </header>

  <nav class="tab-bar" role="tablist" aria-label="Control Panel Tabs">
    <button class="tab-btn" role="tab" type="button" data-tab="quick" aria-selected="true">Quick Actions</button>
  </nav>

  <main>
    <div class="session-strip">
      <div class="session-board">
        <span class="lbl">Board</span>
        <span id="board-label">Waiting for open KiCad PCB...</span>
      </div>
      <button class="mini" id="refresh-session" type="button">Sync</button>
    </div>

    <div class="tab-panel" role="tabpanel" data-tab-panel="quick">
      <section class="panel-box">
        <div class="box-body">
          <div class="action-item">
            <div class="action-top">
              <span class="action-name">PCB Clean</span>
            </div>
            <p class="action-desc">
              Remove default Fab/documentation graphics and hide built-in Reference/Value strings on the open KiCad board.
            </p>
            <div class="btn-row">
              <button id="quick-clean-apply" class="primary" type="button">PCB Clean</button>
            </div>
          </div>

          <div class="action-item">
            <div class="action-top">
              <span class="action-name">Virtual Layer Refresh</span>
            </div>
            <p class="action-desc">
              Rebuild virtual documentation layers (Cutouts, Pin 1, Diodes, Passives, Assembly) onto the open KiCad board.
            </p>
            <div class="btn-row">
              <button id="quick-vdoc-refresh" class="primary" type="button">Refresh Virtual Layers</button>
            </div>
          </div>

          <div class="progress-wrap hidden" id="progress-wrap">
            <div class="progress-meta">
              <span class="progress-stage" id="progress-stage">Idle</span>
              <span id="progress-elapsed">0.0s</span>
            </div>
            <div class="progress-track">
              <div class="progress-fill" id="progress-fill"></div>
            </div>
          </div>
        </div>
      </section>
    </div>

    <section class="terminal-box">
      <div class="box-head">
        <h2 class="box-title">Terminal</h2>
        <div class="term-controls">
          <span class="term-state" id="term-state">IDLE</span>
          <button class="mini" id="term-copy" type="button">Copy</button>
          <button class="mini" id="term-clear" type="button">Clear</button>
        </div>
      </div>
      <div id="terminal" role="log" aria-live="polite"></div>
    </section>
  </main>

  <script>
    const $ = (id) => document.getElementById(id);

    /* ---------- Automatic KiCad Light / Dark theme sync ---------- */
    let kicadThemePref = "auto";
    const osLightQuery = window.matchMedia("(prefers-color-scheme: light)");

    function applyResolvedTheme() {
      const resolved = kicadThemePref === "auto"
        ? (osLightQuery.matches ? "light" : "dark")
        : kicadThemePref;
      document.documentElement.setAttribute("data-theme", resolved);
      const iconUrl = resolved === "light" ? "/icon-light.png" : "/icon.png";
      const img = $("brand-icon");
      if (img && !img.src.endsWith(iconUrl)) img.src = iconUrl;
    }
    osLightQuery.addEventListener("change", applyResolvedTheme);
    applyResolvedTheme();

    /* ---------- VT100 / ANSI SGR Streaming Terminal Engine ---------- */
    const ANSI_16 = [
      "#1b1d21", "#e55b66", "#4fd176", "#f0b84c",
      "#3aa3ff", "#bc93f9", "#0aadff", "#d6dde7",
      "#6b7685", "#ff7b85", "#5ce082", "#ffd97d",
      "#5cc8ff", "#d8baff", "#5cc8ff", "#ffffff",
    ];

    function ansi256ToHex(n) {
      if (n < 16) return ANSI_16[n];
      if (n >= 232) {
        const v = 8 + (n - 232) * 10;
        return `rgb(${v},${v},${v})`;
      }
      const idx = n - 16;
      const r = Math.floor(idx / 36);
      const g = Math.floor((idx % 36) / 6);
      const b = idx % 6;
      const step = (c) => (c === 0 ? 0 : 55 + c * 40);
      return `rgb(${step(r)},${step(g)},${step(b)})`;
    }

    class AnsiTerminal {
      constructor(el, maxLines = 1500) {
        this.el = el;
        this.maxLines = maxLines;
        this.style = this._defaultStyle();
        this.currentLineEl = null;
        this.rawPlainLines = [];
        this.currentPlain = "";
        this._escBuf = "";
      }

      _defaultStyle() {
        return { fg: null, bg: null, bold: false, dim: false, italic: false, underline: false, inverse: false };
      }

      clear() {
        this.el.textContent = "";
        this.style = this._defaultStyle();
        this.currentLineEl = null;
        this.rawPlainLines = [];
        this.currentPlain = "";
        this._escBuf = "";
      }

      getPlainText() {
        return [...this.rawPlainLines, this.currentPlain].join("\\n");
      }

      _ensureLine() {
        if (!this.currentLineEl) {
          const div = document.createElement("div");
          div.className = "term-line";
          this.el.appendChild(div);
          this.currentLineEl = div;
          while (this.el.childNodes.length > this.maxLines) {
            this.el.removeChild(this.el.firstChild);
          }
        }
        return this.currentLineEl;
      }

      _commitLine() {
        this._ensureLine();
        this.rawPlainLines.push(this.currentPlain);
        if (this.rawPlainLines.length > this.maxLines) {
          this.rawPlainLines.shift();
        }
        this.currentPlain = "";
        this.currentLineEl = null;
      }

      _clearCurrentLine() {
        if (this.currentLineEl) {
          this.currentLineEl.textContent = "";
        }
        this.currentPlain = "";
      }

      _appendRun(text) {
        if (!text) return;
        const lineEl = this._ensureLine();
        const span = document.createElement("span");
        const s = this.style;
        const cls = [];
        if (s.bold) cls.push("ansi-bold");
        if (s.dim) cls.push("ansi-dim");
        if (s.italic) cls.push("ansi-italic");
        if (s.underline) cls.push("ansi-underline");
        if (cls.length) span.className = cls.join(" ");
        const fg = s.inverse ? (s.bg || "var(--km-term-bg)") : s.fg;
        const bg = s.inverse ? (s.fg || "var(--km-term-fg)") : s.bg;
        if (fg) span.style.color = fg;
        if (bg) span.style.backgroundColor = bg;
        span.textContent = text;
        lineEl.appendChild(span);
        this.currentPlain += text;
      }

      _applySgr(paramsText) {
        const codes = paramsText === "" ? [0] : paramsText.split(";").map((x) => parseInt(x || "0", 10));
        for (let i = 0; i < codes.length; i++) {
          const c = codes[i];
          if (c === 0) this.style = this._defaultStyle();
          else if (c === 1) this.style.bold = true;
          else if (c === 2) this.style.dim = true;
          else if (c === 3) this.style.italic = true;
          else if (c === 4) this.style.underline = true;
          else if (c === 7) this.style.inverse = true;
          else if (c === 22) { this.style.bold = false; this.style.dim = false; }
          else if (c === 23) this.style.italic = false;
          else if (c === 24) this.style.underline = false;
          else if (c === 27) this.style.inverse = false;
          else if (c >= 30 && c <= 37) this.style.fg = ANSI_16[c - 30];
          else if (c === 39) this.style.fg = null;
          else if (c >= 40 && c <= 47) this.style.bg = ANSI_16[c - 40];
          else if (c === 49) this.style.bg = null;
          else if (c >= 90 && c <= 97) this.style.fg = ANSI_16[c - 90 + 8];
          else if (c >= 100 && c <= 107) this.style.bg = ANSI_16[c - 100 + 8];
          else if ((c === 38 || c === 48) && i + 1 < codes.length) {
            const isFg = c === 38;
            if (codes[i + 1] === 5 && i + 2 < codes.length) {
              const col = ansi256ToHex(codes[i + 2]);
              if (isFg) this.style.fg = col; else this.style.bg = col;
              i += 2;
            } else if (codes[i + 1] === 2 && i + 4 < codes.length) {
              const col = `rgb(${codes[i + 2]},${codes[i + 3]},${codes[i + 4]})`;
              if (isFg) this.style.fg = col; else this.style.bg = col;
              i += 4;
            }
          }
        }
      }

      write(chunk) {
        const pinned = (this.el.scrollHeight - this.el.scrollTop - this.el.clientHeight) < 36;
        const text = this._escBuf + chunk;
        this._escBuf = "";
        let i = 0;
        let runStart = 0;

        const flushRun = (end) => {
          if (end > runStart) {
            this._appendRun(text.slice(runStart, end));
          }
        };

        while (i < text.length) {
          const ch = text[i];
          if (ch === "\\r") {
            flushRun(i);
            if (i + 1 < text.length && text[i + 1] === "\\n") {
              this._commitLine();
              i += 2;
            } else {
              this._clearCurrentLine();
              i += 1;
            }
            runStart = i;
            continue;
          }
          if (ch === "\\n") {
            flushRun(i);
            this._commitLine();
            i += 1;
            runStart = i;
            continue;
          }
          if (ch === "\\x1b") {
            flushRun(i);
            if (i + 1 >= text.length) {
              this._escBuf = text.slice(i);
              runStart = text.length;
              break;
            }
            if (text[i + 1] === "[") {
              let j = i + 2;
              while (j < text.length && !/[A-Za-z]/.test(text[j])) j++;
              if (j >= text.length) {
                this._escBuf = text.slice(i);
                runStart = text.length;
                break;
              }
              const cmd = text[j];
              const params = text.slice(i + 2, j);
              if (cmd === "m") {
                this._applySgr(params);
              } else if (cmd === "K") {
                this._clearCurrentLine();
              }
              i = j + 1;
              runStart = i;
              continue;
            }
            i += 2;
            runStart = i;
            continue;
          }
          i += 1;
        }
        flushRun(text.length);
        if (pinned) {
          this.el.scrollTop = this.el.scrollHeight;
        }
      }
    }

    const term = new AnsiTerminal($("terminal"));
    let activeStream = null;
    let timerHandle = null;
    let jobStartMs = 0;

    /* ---------- Extensible tab-group controller ---------- */
    function setActiveTab(tabId) {
      document.querySelectorAll(".tab-btn[data-tab]").forEach((btn) => {
        btn.setAttribute("aria-selected", String(btn.dataset.tab === tabId));
      });
      document.querySelectorAll(".tab-panel[data-tab-panel]").forEach((panel) => {
        panel.classList.toggle("hidden", panel.dataset.tabPanel !== tabId);
      });
    }
    document.querySelectorAll(".tab-btn[data-tab]").forEach((btn) => {
      btn.onclick = () => setActiveTab(btn.dataset.tab);
    });

    function setBusy(busy) {
      $("quick-clean-apply").disabled = busy;
      $("quick-vdoc-refresh").disabled = busy;
    }

    function setTermState(label, kind = "") {
      const el = $("term-state");
      el.textContent = label;
      el.className = "term-state" + (kind ? " " + kind : "");
    }

    function updateProgress(stageText, pct, kind = "") {
      $("progress-wrap").classList.remove("hidden");
      $("progress-stage").textContent = stageText;
      const fill = $("progress-fill");
      fill.className = "progress-fill" + (kind ? " " + kind : "");
      if (typeof pct === "number") {
        fill.style.width = Math.max(4, Math.min(100, Math.round(pct * 100))) + "%";
      }
    }

    function startElapsedTimer() {
      stopElapsedTimer();
      jobStartMs = performance.now();
      $("progress-elapsed").textContent = "0.0s";
      timerHandle = setInterval(() => {
        const s = (performance.now() - jobStartMs) / 1000;
        $("progress-elapsed").textContent = s.toFixed(1) + "s";
      }, 100);
    }

    function stopElapsedTimer(finalSec = null) {
      if (timerHandle) {
        clearInterval(timerHandle);
        timerHandle = null;
      }
      if (typeof finalSec === "number") {
        $("progress-elapsed").textContent = finalSec.toFixed(2) + "s";
      }
    }

    async function refreshHealth() {
      try {
        const r = await fetch("/health");
        const data = await r.json();
        $("daemon-version").textContent = `kcr daemon v${data.version} · kicad-monkey ${data.controlled_dependencies["kicad-monkey"] || "?"}`;
      } catch (_) {
        $("daemon-version").textContent = "Daemon offline";
      }
    }

    async function refreshSession() {
      const badge = $("kicad-status");
      try {
        const r = await fetch("/api/v1/kicad/session");
        const data = await r.json();
        if (data.kicad_theme === "light" || data.kicad_theme === "dark" || data.kicad_theme === "auto") {
          kicadThemePref = data.kicad_theme;
          applyResolvedTheme();
        }
        if (data.connected) {
          badge.className = "status-badge ok";
          badge.innerHTML = `<span class="dot"></span>${data.kicad_version || "KiCad"}`;
          $("board-label").textContent = `${data.board_name}${data.is_dirty ? " *" : ""}`;
          $("board-label").title = data.board_path || "";
        } else {
          badge.className = "status-badge warn";
          badge.innerHTML = `<span class="dot"></span>Offline`;
          $("board-label").textContent = data.reason || "Open a PCB in KiCad with IPC API enabled";
        }
      } catch (err) {
        badge.className = "status-badge warn";
        badge.innerHTML = `<span class="dot"></span>Error`;
        $("board-label").textContent = String(err);
      }
    }

    async function runStreamingJob(endpoint, body) {
      if (activeStream) {
        activeStream.close();
        activeStream = null;
      }
      setBusy(true);
      setTermState("RUNNING", "running");
      updateProgress("Starting job...", 0.08);
      startElapsedTimer();

      if (term.getPlainText().trim().length > 0) {
        term.write("\\x1b[2m────────────────────────────────────────────────────────\\x1b[0m\\n");
      }

      try {
        const res = await fetch(endpoint, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        });
        const job = await res.json();
        if (!res.ok || !job.job_id) {
          throw new Error(job.error || "Failed to launch job");
        }

        const es = new EventSource(job.stream_url);
        activeStream = es;

        es.addEventListener("ansi", (ev) => {
          const payload = JSON.parse(ev.data);
          term.write(payload.data || "");
        });

        es.addEventListener("stage", (ev) => {
          const payload = JSON.parse(ev.data);
          updateProgress(payload.stage || "Running...", payload.progress);
        });

        es.addEventListener("done", (ev) => {
          const payload = JSON.parse(ev.data);
          es.close();
          if (activeStream === es) activeStream = null;
          stopElapsedTimer(payload.elapsed_s);
          setBusy(false);
          if (payload.exit_code === 0) {
            setTermState("EXIT 0", "ok");
            updateProgress("Complete", 1.0, "done");
          } else {
            setTermState(`EXIT ${payload.exit_code}`, "err");
            updateProgress(payload.error || "Failed", 1.0, "err");
          }
          refreshSession();
        });

        es.onerror = () => {
          if (es.readyState === EventSource.CLOSED) return;
          es.close();
          if (activeStream === es) activeStream = null;
          stopElapsedTimer();
          setBusy(false);
          setTermState("DISCONNECTED", "err");
          updateProgress("Stream disconnected", 1.0, "err");
        };
      } catch (err) {
        term.write(`\\x1b[91m✗ ${String(err)}\\x1b[0m\\n`);
        stopElapsedTimer();
        setBusy(false);
        setTermState("ERROR", "err");
        updateProgress(String(err), 1.0, "err");
      }
    }

    $("quick-clean-apply").onclick = () =>
      runStreamingJob("/api/v1/jobs/pcb-clean", {
        schema: "kicad_cruncher.daemon.pcb.layer_cleanup.request.a0",
        mode: "live",
        apply: true,
      });

    $("quick-vdoc-refresh").onclick = () =>
      runStreamingJob("/api/v1/jobs/vdoc-refresh", {});

    $("term-clear").onclick = () => {
      term.clear();
      setTermState("IDLE");
    };
    $("term-copy").onclick = async () => {
      try {
        await navigator.clipboard.writeText(term.getPlainText());
        $("term-copy").textContent = "Copied";
        setTimeout(() => { $("term-copy").textContent = "Copy"; }, 1200);
      } catch (_) {}
    };
    $("refresh-session").onclick = refreshSession;

    term.write("\\x1b[96m\\x1b[1mKiCad Monkey\\x1b[0m \\x1b[2m— streaming ANSI terminal ready.\\x1b[0m\\n");
    refreshHealth();
    refreshSession();
  </script>
</body>
</html>
"""
