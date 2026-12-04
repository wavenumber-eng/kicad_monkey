/* Lightweight Three.js GLB viewer custom element (<wn-glb-viewer>).
 * Loaded only on documentation pages that embed a 3D .glb preview.
 */
const THREE_CDN = "https://cdn.jsdelivr.net/npm/three@0.170.0";

const STYLE = `
:host {
  display: block;
  margin: 1.1rem 0;
  font-family: var(--mk-body-font, 'KiCad Stroke', Consolas, monospace);
}
.card {
  border: 1px solid var(--mk-border, #04496b);
  border-radius: var(--mk-radius, 0);
  overflow: hidden;
  background: var(--mk-panel, #040b13);
  box-shadow: var(--mk-glow, none);
}
.bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 12px;
  border-bottom: 1px solid var(--mk-border, #04496b);
  background: var(--mk-panel-raised, #071322);
  font-size: 0.82rem;
  color: var(--mk-text-dim, #72aeca);
}
.bar .name { font-family: var(--mk-body-font, 'KiCad Stroke', monospace); color: var(--mk-accent-bright, #7bd3ff); }
.bar .btns { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
button, a.btn {
  appearance: none;
  border: 1px solid var(--mk-border, #04496b);
  background: var(--mk-panel, #040b13);
  color: var(--mk-text, #c9edff);
  border-radius: var(--mk-radius, 0);
  padding: 3px 9px;
  font: inherit;
  font-size: 0.8rem;
  cursor: pointer;
  text-decoration: none;
}
button:hover, a.btn:hover {
  border-color: var(--mk-accent, #0aadff);
  color: var(--mk-accent-bright, #7bd3ff);
}
.viewport {
  position: relative;
  width: 100%;
  height: 440px;
  background: radial-gradient(circle at 50% 35%, var(--mk-panel-raised, #071322) 0%, var(--mk-bg, #02050a) 100%);
}
canvas { display: block; width: 100%; height: 100%; }
.status {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--mk-text-dim, #72aeca);
  font-size: 0.85rem;
  pointer-events: none;
}
.hint {
  position: absolute;
  bottom: 10px;
  left: 50%;
  transform: translateX(-50%);
  padding: 3px 10px;
  border-radius: var(--mk-radius, 0);
  background: var(--mk-panel, #040b13);
  border: 1px solid var(--mk-border, #04496b);
  color: var(--mk-text-dim, #72aeca);
  font-size: 0.75rem;
  pointer-events: none;
  white-space: nowrap;
}
`;

let threeModulesPromise = null;
function loadThree() {
  if (!threeModulesPromise) {
    threeModulesPromise = Promise.all([
      import("three"),
      import("three/addons/controls/OrbitControls.js"),
      import("three/addons/loaders/GLTFLoader.js"),
      import("three/addons/environments/RoomEnvironment.js"),
    ]).then(([THREE, { OrbitControls }, { GLTFLoader }, { RoomEnvironment }]) => ({
      THREE,
      OrbitControls,
      GLTFLoader,
      RoomEnvironment,
    }));
  }
  return threeModulesPromise;
}

class WnGlbViewer extends HTMLElement {
  connectedCallback() {
    if (this._initialized) return;
    this._initialized = true;
    const src = this.getAttribute("src") || "";
    const label = this.getAttribute("label") || src.split("/").pop() || "model.glb";
    const root = this.attachShadow({ mode: "open" });
    root.innerHTML = `
      <style>${STYLE}</style>
      <div class="card">
        <div class="bar">
          <span class="name"></span>
          <div class="btns">
            <button type="button" data-view="iso">Iso</button>
            <button type="button" data-view="top">Top</button>
            <button type="button" data-view="bottom">Bottom</button>
            <button type="button" data-view="reset">Reset</button>
            <a class="btn" target="_blank" rel="noopener">Download GLB</a>
          </div>
        </div>
        <div class="viewport">
          <canvas></canvas>
          <div class="status">Loading 3D Micro-STEP preview&hellip;</div>
          <div class="hint">Drag to orbit &middot; Right-drag to pan &middot; Scroll to zoom</div>
        </div>
      </div>
    `;
    root.querySelector(".name").textContent = label;
    const dl = root.querySelector("a.btn");
    dl.setAttribute("href", src);

    const viewport = root.querySelector(".viewport");
    const canvas = root.querySelector("canvas");
    const status = root.querySelector(".status");

    this._initScene(src, viewport, canvas, status, root).catch((err) => {
      status.textContent = `3D preview unavailable (${err && err.message ? err.message : "offline"})`;
    });
  }

  async _initScene(src, viewport, canvas, status, root) {
    const { THREE, OrbitControls, GLTFLoader, RoomEnvironment } = await loadThree();
    const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.38;

    const scene = new THREE.Scene();
    // Provide bright neutral studio IBL so metallic PBR copper & solder-mask materials shine instead of reflecting black!
    const pmrem = new THREE.PMREMGenerator(renderer);
    scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
    pmrem.dispose();

    const camera = new THREE.PerspectiveCamera(36, 1, 0.05, 5000);

    scene.add(new THREE.HemisphereLight(0xf0f9ff, 0x3b5b7a, 1.25));
    const key = new THREE.DirectionalLight(0xffffff, 1.85);
    key.position.set(1.2, 1.8, 2.0);
    scene.add(key);
    const fill = new THREE.DirectionalLight(0x93c5fd, 0.95);
    fill.position.set(-1.5, -1.0, 1.2);
    scene.add(fill);
    const rim = new THREE.DirectionalLight(0xffffff, 0.75);
    rim.position.set(0.0, 0.5, -2.0);
    scene.add(rim);

    const controls = new OrbitControls(camera, canvas);
    controls.enableDamping = true;
    controls.dampingFactor = 0.08;

    const resize = () => {
      const w = viewport.clientWidth || 640;
      const h = viewport.clientHeight || 440;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
    };
    resize();
    const ro = new ResizeObserver(resize);
    ro.observe(viewport);

    let radius = 40;
    const setView = (mode) => {
      const dist = radius * 2.25;
      controls.target.set(0, 0, 0);
      if (mode === "top") {
        camera.position.set(0, 0.001, dist);
      } else if (mode === "bottom") {
        camera.position.set(0, -0.001, -dist);
      } else {
        camera.position.set(dist * 0.55, -dist * 0.65, dist * 0.62);
      }
      camera.up.set(0, 0, 1);
      if (mode === "top" || mode === "bottom") {
        camera.up.set(0, 1, 0);
      }
      camera.lookAt(0, 0, 0);
      controls.update();
    };

    root.querySelectorAll("button[data-view]").forEach((btn) => {
      btn.addEventListener("click", () => setView(btn.dataset.view));
    });

    const loader = new GLTFLoader();
    loader.load(
      src,
      (gltf) => {
        const model = gltf.scene;
        const box = new THREE.Box3().setFromObject(model);
        const center = box.getCenter(new THREE.Vector3());
        const sphere = box.getBoundingSphere(new THREE.Sphere());
        model.position.sub(center);
        radius = Math.max(sphere.radius, 1.0);
        camera.near = Math.max(radius * 0.005, 0.01);
        camera.far = radius * 40;
        camera.updateProjectionMatrix();
        scene.add(model);
        setView("iso");
        status.style.display = "none";
      },
      undefined,
      (err) => {
        status.textContent = `Could not load ${src} (${err && err.message ? err.message : "error"})`;
      }
    );

    const animate = () => {
      if (!this.isConnected) {
        ro.disconnect();
        renderer.dispose();
        return;
      }
      controls.update();
      renderer.render(scene, camera);
      requestAnimationFrame(animate);
    };
    requestAnimationFrame(animate);
  }
}

if (!customElements.get("wn-glb-viewer")) {
  customElements.define("wn-glb-viewer", WnGlbViewer);
}
