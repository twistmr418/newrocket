import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { EffectComposer } from "three/examples/jsm/postprocessing/EffectComposer.js";
import { RenderPass } from "three/examples/jsm/postprocessing/RenderPass.js";
import { UnrealBloomPass } from "three/examples/jsm/postprocessing/UnrealBloomPass.js";
import { OutlinePass } from "three/examples/jsm/postprocessing/OutlinePass.js";
import { OutputPass } from "three/examples/jsm/postprocessing/OutputPass.js";
import { Line2 } from "three/examples/jsm/lines/Line2.js";
import { LineGeometry } from "three/examples/jsm/lines/LineGeometry.js";
import { LineMaterial } from "three/examples/jsm/lines/LineMaterial.js";
import { dataFloor, Rocket } from "./rocket";
import type { Landings } from "./types";

/** A text label that stays the same size on screen. */
function label(text: string, pos: THREE.Vector3, faint = false): THREE.Sprite {
  const c = document.createElement("canvas");
  const ctx = c.getContext("2d")!;
  const font = `${faint ? 500 : 600} 44px "Archivo Narrow", sans-serif`;
  ctx.font = font;
  c.width = Math.ceil(ctx.measureText(text).width) + 24;
  c.height = 60;
  ctx.font = font;
  ctx.fillStyle = faint ? "rgba(22,24,29,0.7)" : "#16181d";
  ctx.shadowColor = "rgba(250,249,245,0.95)";
  ctx.shadowBlur = 8;
  ctx.fillText(text, 12, 46);
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  const sp = new THREE.Sprite(new THREE.SpriteMaterial({ map: tex, depthTest: false, sizeAttenuation: false, transparent: true }));
  const hpx = 0.02;
  sp.scale.set((hpx * c.width) / c.height, hpx, 1);
  sp.center.set(0.5, 0);
  sp.position.copy(pos);
  sp.renderOrder = 6;
  return sp;
}

/** Categorical colours for landing bodies, in fixed order. */
export const BODY_COLOURS = ["#e0480f", "#2f6fd0", "#0f8a74", "#7a3fb0", "#a87200"];

const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Midday sky: deep blue overhead, pale haze on the horizon, a high sun. */
function skyDome(): THREE.Mesh {
  const g = new THREE.SphereGeometry(4000, 48, 24);
  const m = new THREE.ShaderMaterial({
    side: THREE.BackSide,
    depthWrite: false,
    uniforms: {
      top: { value: new THREE.Color("#3f7bc4") },
      mid: { value: new THREE.Color("#8fb6de") },
      horizon: { value: new THREE.Color("#e8e3d6") },
      sunDir: { value: new THREE.Vector3(-0.4, 0.75, -0.5).normalize() },
      cloudLit: { value: new THREE.Color(1, 1, 1) },
      sunGlow: { value: 1 },
    },
    vertexShader: `varying vec3 vDir; void main(){ vDir = normalize(position); gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.0); }`,
    fragmentShader: `
      uniform vec3 top; uniform vec3 mid; uniform vec3 horizon; uniform vec3 sunDir; uniform vec3 cloudLit; uniform float sunGlow; varying vec3 vDir;
      float hash(vec3 p){ p = fract(p * 0.3183099 + 0.1); p *= 17.0; return fract(p.x * p.y * p.z * (p.x + p.y + p.z)); }
      float noise(vec3 x){
        vec3 i = floor(x); vec3 f = fract(x); f = f * f * (3.0 - 2.0 * f);
        return mix(mix(mix(hash(i), hash(i + vec3(1,0,0)), f.x), mix(hash(i + vec3(0,1,0)), hash(i + vec3(1,1,0)), f.x), f.y),
                   mix(mix(hash(i + vec3(0,0,1)), hash(i + vec3(1,0,1)), f.x), mix(hash(i + vec3(0,1,1)), hash(i + vec3(1,1,1)), f.x), f.y), f.z);
      }
      float fbm(vec3 p){ float v = 0.0; float a = 0.5; for (int i = 0; i < 5; i++) { v += a * noise(p); p *= 2.03; a *= 0.5; } return v; }
      void main(){
        float h = clamp(vDir.y, -0.2, 1.0);
        vec3 c = mix(horizon, mid, smoothstep(0.0, 0.3, h));
        c = mix(c, top, smoothstep(0.25, 1.0, h));
        float sun = max(dot(normalize(vDir), sunDir), 0.0);
        c += (vec3(1.0, 0.95, 0.85) * pow(sun, 24.0) * 0.33 + vec3(1.0, 0.9, 0.8) * pow(sun, 900.0) * 1.2) * sunGlow;
        // Fair-weather cumulus and high cirrus, projected onto a cloud deck
        // so they flatten and crowd towards the horizon.
        if (vDir.y > 0.02) {
          vec2 deck = vDir.xz / (vDir.y + 0.08);
          float cu = fbm(vec3(deck * 1.6, 3.1));
          cu = smoothstep(0.56, 0.78, cu);
          float ci = fbm(vec3(deck.x * 0.6, deck.y * 4.0, 9.7));
          ci = smoothstep(0.55, 0.9, ci) * 0.35;
          float fade = smoothstep(0.02, 0.18, vDir.y);
          float lit = 0.82 + 0.18 * max(dot(normalize(vDir), sunDir), 0.0);
          vec3 cloud = mix(vec3(0.80, 0.82, 0.86), vec3(1.0, 0.99, 0.96), lit) * cloudLit;
          c = mix(c, cloud, (cu * 0.9 + ci) * fade);
        }
        if (vDir.y < 0.0) c = mix(c, horizon * 0.35, smoothstep(0.0, -0.2, vDir.y));
        gl_FragColor = vec4(c, 1.0);
      }`,
  });
  return new THREE.Mesh(g, m);
}

/** Far ridges around the playa: two layers of hills that fade into the haze. */
function ridges(): THREE.Group {
  const g = new THREE.Group();
  const layers: [number, number, string, number][] = [
    [3200, 75, "#a9a7b0", 11],
    [1900, 32, "#9a948f", 29],
  ];
  for (const [R, H, colour, seed] of layers) {
    const n = 512;
    const pos: number[] = [];
    const idx: number[] = [];
    const h = (t: number) => {
      // Sum of a few sines: low, irregular ranges with gaps.
      let v = 0;
      for (let k = 1; k <= 7; k++) v += Math.sin(t * (k * k + 4) + seed * k * 1.7) / (k + 1);
      return Math.max(0, H * (0.35 + 0.4 * v));
    };
    for (let i = 0; i <= n; i++) {
      const t = (i / n) * Math.PI * 2;
      const x = Math.cos(t) * R;
      const z = Math.sin(t) * R;
      pos.push(x, -5, z, x, h(t), z);
      if (i < n) idx.push(2 * i, 2 * i + 2, 2 * i + 1, 2 * i + 1, 2 * i + 2, 2 * i + 3);
    }
    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
    geo.setIndex(idx);
    const m = new THREE.Mesh(geo, new THREE.MeshBasicMaterial({ color: colour, side: THREE.DoubleSide, fog: true }));
    g.add(m);
  }
  return g;
}

/** Playa: fine procedural grain that fades into haze at the horizon. */
function ground(): THREE.Mesh {
  const g = new THREE.PlaneGeometry(8000, 8000, 1, 1);
  g.rotateX(-Math.PI / 2);
  const m = new THREE.MeshStandardMaterial({ color: "#e2d3b4", roughness: 1, metalness: 0 });
  m.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader
      .replace("#include <common>", "#include <common>\nvarying vec3 vW;")
      .replace("#include <worldpos_vertex>", "#include <worldpos_vertex>\nvW = (modelMatrix * vec4(transformed,1.0)).xyz;");
    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
        varying vec3 vW;
        float h21(vec2 p){ p = fract(p*vec2(123.34,456.21)); p += dot(p,p+45.32); return fract(p.x*p.y); }
        float n2(vec2 p){ vec2 i=floor(p), f=fract(p); f=f*f*(3.0-2.0*f);
          return mix(mix(h21(i),h21(i+vec2(1,0)),f.x), mix(h21(i+vec2(0,1)),h21(i+vec2(1,1)),f.x), f.y); }`,
      )
      .replace(
        "#include <color_fragment>",
        `#include <color_fragment>
        float grain = n2(vW.xz*14.0)*0.3 + n2(vW.xz*2.2)*0.35 + n2(vW.xz*0.3)*0.2 + n2(vW.xz*0.02)*0.15;
        diffuseColor.rgb *= 0.7 + 0.45*grain;
        // Dried-mud cracks: thin dark seams of a cell pattern near the pad.
        vec2 q = vW.xz*1.6; vec2 qi = floor(q); vec2 qf = fract(q); float d1 = 8.0, d2 = 8.0;
        for (int j=-1;j<=1;j++) for (int i=-1;i<=1;i++) { vec2 o = vec2(float(i),float(j));
          vec2 pnt = o + vec2(h21(qi+o), h21(qi+o+17.0)) - qf; float dd = dot(pnt,pnt);
          if (dd < d1) { d2 = d1; d1 = dd; } else if (dd < d2) d2 = dd; }
        float crack = 1.0 - smoothstep(0.0, 0.03, sqrt(d2) - sqrt(d1));
        diffuseColor.rgb *= 1.0 - crack*0.14*smoothstep(25.0, 3.0, length(vW.xz));
        // Range markings: rings every 100 m around the pad.
        float r = length(vW.xz);
        float dr = abs(mod(r + 50.0, 100.0) - 50.0);
        float ring = (1.0 - smoothstep(0.0, max(fwidth(r) * 1.4, 0.25), dr)) * step(20.0, r);
        diffuseColor.rgb = mix(diffuseColor.rgb, vec3(0.42,0.36,0.28), ring*0.3);`,
      );
  };
  const mesh = new THREE.Mesh(g, m);
  mesh.receiveShadow = true;
  return mesh;
}

/** A soft dark spot on the ground under something resting on it. */
let shadowTex: THREE.Texture | null = null;
function contactShadow(x: number, z: number, r: number, strength: number): THREE.Mesh {
  if (!shadowTex) {
    const c = document.createElement("canvas");
    c.width = c.height = 64;
    const ctx = c.getContext("2d")!;
    const gr = ctx.createRadialGradient(32, 32, 0, 32, 32, 32);
    gr.addColorStop(0, "rgba(0,0,0,1)");
    gr.addColorStop(0.45, "rgba(0,0,0,0.55)");
    gr.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = gr;
    ctx.fillRect(0, 0, 64, 64);
    shadowTex = new THREE.CanvasTexture(c);
  }
  const m = new THREE.Mesh(
    new THREE.PlaneGeometry(2 * r, 2 * r),
    new THREE.MeshBasicMaterial({ map: shadowTex, transparent: true, opacity: strength, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2 }),
  );
  m.rotation.x = -Math.PI / 2;
  m.position.set(x, 0.0015, z);
  m.renderOrder = 1;
  return m;
}

/** Launch rail and pad: a black rail on a steel stand. */
/** A steel rod between two points. */
function strut(from: THREE.Vector3, to: THREE.Vector3, r: number, mat: THREE.Material): THREE.Mesh {
  const len = from.distanceTo(to);
  const m = new THREE.Mesh(new THREE.CylinderGeometry(r, r, len, 10), mat);
  m.position.copy(from).add(to).multiplyScalar(0.5);
  m.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), to.clone().sub(from).normalize());
  m.castShadow = true;
  return m;
}

/**
 * The pad: a tripod stand, a 1010 rail with its slot, a brace, and a blast
 * deflector under the nozzle. Sized to the rocket. The rail sits at x = 0.
 */
function launcher(height: number, L: number): THREE.Group {
  const k = Math.min(1.4, Math.max(0.45, L / 1.5));
  const g = new THREE.Group();
  const steel = new THREE.MeshStandardMaterial({ color: "#7c818c", metalness: 0.85, roughness: 0.38 });
  const anodised = new THREE.MeshStandardMaterial({ color: "#6d727c", metalness: 0.8, roughness: 0.55 });
  const soot = new THREE.MeshStandardMaterial({ color: "#3a3532", metalness: 0.5, roughness: 0.75 });

  // 1010 rail: a square bar with a dark slot facing the rocket.
  const w = 0.0254;
  const rail = new THREE.Mesh(new THREE.BoxGeometry(w, height, w), anodised);
  rail.position.set(-w / 2, height / 2 + 0.06 * k, 0);
  rail.castShadow = true;
  g.add(rail);
  const slot = new THREE.Mesh(new THREE.BoxGeometry(0.002, height, 0.0065), new THREE.MeshBasicMaterial({ color: "#07080b" }));
  slot.position.set(0.0005, rail.position.y, 0);
  g.add(slot);

  // Stand: a hub at the rail foot and three splayed legs to the ground.
  const hubY = 0.06 * k;
  const hub = new THREE.Mesh(new THREE.BoxGeometry(0.07 * k, 0.05 * k, 0.07 * k), steel);
  hub.position.set(-w / 2, hubY, 0);
  hub.castShadow = true;
  g.add(hub);
  const foot = 0.55 * k;
  // Feet: flat pads standing on the ground, the legs ending on top of them
  // (not in the ground), each with a soft contact shadow so they read as
  // resting on the playa from any angle.
  const padH = 0.012 * k;
  for (let i = 0; i < 3; i++) {
    const a = (i / 3) * Math.PI * 2 + Math.PI / 6;
    const end = new THREE.Vector3(Math.cos(a) * foot - w / 2, padH, Math.sin(a) * foot);
    g.add(strut(new THREE.Vector3(-w / 2, hubY + 0.03 * k, 0), end, 0.008 * k + 0.003, steel));
    const pad = new THREE.Mesh(new THREE.CylinderGeometry(0.036 * k, 0.04 * k, padH, 20), steel);
    pad.position.copy(end).setY(padH / 2);
    pad.castShadow = true;
    pad.receiveShadow = true;
    g.add(pad);
    g.add(contactShadow(end.x, end.z, 0.08 * k, 0.55));
  }
  g.add(contactShadow(-w / 2, 0, 0.16 * k, 0.35));
  // Brace from the back leg up the rail, footed on the ground.
  g.add(strut(new THREE.Vector3(-foot * 0.55, padH * 0.5, 0), new THREE.Vector3(-w, height * 0.38, 0), 0.006 * k + 0.002, steel));
  g.add(contactShadow(-foot * 0.55, 0, 0.04 * k, 0.4));

  // Blast deflector under the nozzle, sooted in the middle.
  const defl = new THREE.Mesh(new THREE.BoxGeometry(0.16 * k, 0.005, 0.16 * k), steel);
  defl.position.set(0.05, 0.035 * k, 0);
  defl.rotation.z = -0.35;
  defl.castShadow = true;
  defl.receiveShadow = true;
  g.add(defl);
  const burn = new THREE.Mesh(new THREE.CircleGeometry(0.07 * k, 24), soot);
  burn.rotation.x = -Math.PI / 2;
  burn.position.set(0, 0.0035, 0);
  defl.add(burn);
  return g;
}

export type CamMode = "director" | "range" | "chase";

/** Screen angle of the rocket in the director's chase shot, from horizontal. */
const CHASE_TILT = THREE.MathUtils.degToRad(25);

export interface Pick {
  index: number;
  point: THREE.Vector3;
}

/** The 3D world: sky, ground, launcher, the rocket and the camera. */
export class Stage {
  readonly renderer: THREE.WebGLRenderer;
  readonly scene = new THREE.Scene();
  readonly camera: THREE.PerspectiveCamera;
  readonly controls: OrbitControls;
  private composer: EffectComposer;
  private bloom: UnrealBloomPass;
  private outline: OutlinePass;
  private sun: THREE.DirectionalLight;
  private hemi: THREE.HemisphereLight;
  private skies: THREE.ShaderMaterial[] = [];
  private envScene = new THREE.Scene();
  private pmrem: THREE.PMREMGenerator;
  private envTarget: THREE.WebGLRenderTarget | null = null;
  /** Unit vector from the scene towards the sun (for the shadow light, kept above 8°). */
  private sunOff = new THREE.Vector3(-6, 3.2, -8).normalize();
  private lastSun: [number, number] | null = null;
  /** Where the director last framed the rocket. */
  private lastAt: THREE.Vector3 | null = null;
  private rail: THREE.Group | null = null;
  /** The rocket stands on the pad inside this; flight moves this. */
  readonly carrier = new THREE.Group();
  rocket: Rocket | null = null;
  private raycaster = new THREE.Raycaster();
  private pointer = new THREE.Vector2();
  private flyTo: { from: THREE.Vector3; to: THREE.Vector3; tFrom: THREE.Vector3; tTo: THREE.Vector3; start: number; dur: number } | null = null;
  private trails = new THREE.Group();
  private landings = new THREE.Group();
  /** Per-frame hook; return true while it animates something (keeps frames coming). */
  onFrame: ((now: number) => boolean | void) | null = null;
  /** Render frames until this time (ms); otherwise the scene is idle and not redrawn. */
  private activeUntil = 0;
  private lastRender = 0;
  /** Frame-time average (ms) for the automatic resolution. */
  private frameMs = 16;
  private slowFor = 0;
  private fastFor = 0;
  private quality = 0;
  private readonly ratios: number[];
  /** Follow the carrier with the camera (flight replay). */
  follow = false;
  /**
   * Replay camera. "range": a tracking camera on a tripod out on the playa
   * that pans and zooms to keep the rocket in frame, like launch footage.
   * "chase": rides along with the rocket; drag to orbit around it.
   */
  camMode: CamMode = "director";
  /**
   * Director camera state, set by the replay each frame: `blend` 0 (ground
   * observer) to 1 (chase), `close` 0..1 eases in towards a paused moment,
   * `hold` hands the camera to the user (orbit) while paused.
   */
  director = { blend: 0, close: 0, hold: false, free: false };
  private directorDist = 1;
  private rangeCam = new THREE.Vector3();
  /** The tracking camera's aim and zoom, eased like a person on a tripod. */
  private aim: THREE.Vector3 | null = null;
  private zoom = 0;
  private lastTick = 0;
  private frameDt = 0;

  constructor(readonly host: HTMLElement) {
    this.renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
    // Resolution steps the app may drop to when frames run slow.
    const top = Math.min(window.devicePixelRatio, 2);
    this.ratios = [top, ...[1.5, 1.25, 1, 0.8].filter((r) => r < top)];
    this.renderer.setPixelRatio(top);
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.0;
    this.renderer.shadowMap.enabled = true;
    this.renderer.localClippingEnabled = true;
    this.renderer.shadowMap.type = THREE.PCFShadowMap;
    host.append(this.renderer.domElement);

    this.camera = new THREE.PerspectiveCamera(35, 1, 0.01, 10000);
    this.camera.position.set(3, 1.6, 4);

    const sky = skyDome();
    this.scene.add(sky);
    // Pale haze, the colour of the horizon, so the playa melts into the sky.
    this.scene.fog = new THREE.FogExp2("#d9d6cc", 0.0005);

    // Reflections from the same sky.
    this.pmrem = new THREE.PMREMGenerator(this.renderer);
    const envSky = skyDome();
    this.envScene.add(envSky);
    this.skies = [sky.material as THREE.ShaderMaterial, envSky.material as THREE.ShaderMaterial];
    this.envTarget = this.pmrem.fromScene(this.envScene, 0.02);
    this.scene.environment = this.envTarget.texture;
    this.scene.environmentIntensity = 0.9;

    this.hemi = new THREE.HemisphereLight("#cfe0ff", "#b8a585", 1.1);
    this.scene.add(this.hemi);
    this.sun = new THREE.DirectionalLight("#fff4e2", 3.2);
    this.sun.position.set(-4, 9, -5);
    this.sun.castShadow = true;
    this.sun.shadow.mapSize.set(2048, 2048);
    this.sun.shadow.bias = -0.0004;
    this.sun.shadow.normalBias = 0.02;
    this.scene.add(this.sun);
    this.scene.add(this.sun.target);
    const rim = new THREE.DirectionalLight("#ffffff", 0.4);
    rim.position.set(5, 4, 6);
    this.scene.add(rim);

    this.scene.add(ground());
    this.scene.add(ridges());
    this.scene.add(this.carrier);
    this.scene.add(this.trails);
    this.scene.add(this.landings);

    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.enableDamping = true;
    this.controls.dampingFactor = 0.08;
    this.controls.maxPolarAngle = Math.PI * 0.495;
    this.controls.minDistance = 0.05;
    this.controls.maxDistance = 3000;
    this.controls.zoomSpeed = 2.6;
    this.controls.addEventListener("change", () => this.invalidate());
    // Ctrl (or Shift) + scroll slides the view along the rocket instead of zooming.
    this.renderer.domElement.addEventListener(
      "wheel",
      (e) => {
        if (!(e.ctrlKey || e.shiftKey) || !this.rocket || this.follow) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        const axis = new THREE.Vector3(0, 1, 0).transformDirection(this.rocket.group.matrixWorld);
        const base = new THREE.Vector3().setFromMatrixPosition(this.rocket.group.matrixWorld);
        const L = this.rocket.length;
        const along = this.controls.target.clone().sub(base).dot(axis);
        const step = -Math.sign(e.deltaY || e.deltaX) * Math.min(Math.abs(e.deltaY || e.deltaX), 120) * L * 0.0012;
        const next = THREE.MathUtils.clamp(along + step, 0, L);
        const move = axis.multiplyScalar(next - along);
        this.controls.target.add(move);
        this.camera.position.add(move);
        this.flyTo = null;
        this.invalidate();
      },
      { capture: true, passive: false },
    );
    // Paused on a moment: the first drag hands the camera to the user.
    this.renderer.domElement.addEventListener(
      "pointerdown",
      () => {
        if (this.follow && this.camMode === "director" && this.director.hold) {
          this.director.free = true;
          this.controls.enabled = true;
        }
      },
      { capture: true },
    );
    // Any input may change what is shown: draw for a moment after it.
    for (const ev of ["pointerdown", "pointermove", "pointerup", "wheel", "keydown", "input", "change", "click"]) {
      window.addEventListener(ev, () => this.invalidate(), { passive: true, capture: true });
    }

    // Multisampled target, so edges stay smooth through the effects.
    const rt = new THREE.WebGLRenderTarget(1, 1, { samples: 4, type: THREE.HalfFloatType });
    this.composer = new EffectComposer(this.renderer, rt);
    this.composer.addPass(new RenderPass(this.scene, this.camera));
    // Safety-orange outline around the selected part, seen through others.
    this.outline = new OutlinePass(new THREE.Vector2(256, 256), this.scene, this.camera);
    this.outline.visibleEdgeColor.set("#f2551d");
    this.outline.hiddenEdgeColor.set("#a33a12");
    this.outline.edgeStrength = 4;
    this.outline.edgeThickness = 1;
    this.composer.addPass(this.outline);
    this.bloom = new UnrealBloomPass(new THREE.Vector2(256, 256), 0.35, 0.6, 0.82);
    this.composer.addPass(this.bloom);
    this.composer.addPass(new OutputPass());

    new ResizeObserver(() => this.resize()).observe(host);
    this.resize();
    this.renderer.setAnimationLoop((t) => this.tick(t));
  }

  /**
   * Light the range for a sun at this elevation and azimuth (degrees,
   * azimuth clockwise from north; north is -z). Blends a midday sky into a
   * golden low sun, twilight and night, and re-renders the reflections.
   */
  setSun(elevation: number, azimuth: number) {
    // Re-rendering the reflections is the costly part: skip a sun that has not moved.
    if (this.lastSun && Math.abs(this.lastSun[0] - elevation) < 0.25 && Math.abs(this.lastSun[1] - azimuth) < 0.25) return;
    this.lastSun = [elevation, azimuth];
    const rad = Math.PI / 180;
    const dir = (el: number) =>
      new THREE.Vector3(Math.sin(azimuth * rad) * Math.cos(el * rad), Math.sin(el * rad), -Math.cos(azimuth * rad) * Math.cos(el * rad)).normalize();
    const smooth = (a: number, b: number, x: number) => {
      const t = Math.min(1, Math.max(0, (x - a) / (b - a)));
      return t * t * (3 - 2 * t);
    };
    const day = smooth(4, 22, elevation);
    const night = smooth(-1, -10, elevation);
    const pick = (dayC: string, lowC: string, nightC: string) =>
      new THREE.Color(lowC).lerp(new THREE.Color(dayC), day).lerp(new THREE.Color(nightC), night);
    const top = pick("#3f7bc4", "#36609c", "#0a1222");
    const mid = pick("#8fb6de", "#b79c90", "#15213a");
    const horizon = pick("#e8e3d6", "#f0a868", "#283149");
    const cloud = pick("#ffffff", "#ffc9a0", "#2a3142");
    const sd = dir(elevation);
    for (const m of this.skies) {
      m.uniforms.top.value.copy(top);
      m.uniforms.mid.value.copy(mid);
      m.uniforms.horizon.value.copy(horizon);
      m.uniforms.sunDir.value.copy(sd);
      m.uniforms.cloudLit.value.copy(cloud);
      m.uniforms.sunGlow.value = 1 - night;
    }
    (this.scene.fog as THREE.FogExp2).color.copy(horizon).lerp(new THREE.Color("#d9d6cc"), day * 0.6);
    const up = smooth(-2, 8, elevation);
    // After dark the same light becomes a cool moon, so the rocket and its heat map still read.
    this.sun.intensity = 3.2 * up + 1.1 * night;
    this.sun.color.set("#ffb36b").lerp(new THREE.Color("#fff4e2"), day).lerp(new THREE.Color("#a9bce6"), night);
    this.hemi.intensity = 0.55 + 0.55 * (1 - night) * (0.45 + 0.55 * day);
    this.hemi.color.set(night > 0.5 ? "#41527a" : "#cfe0ff");
    this.scene.environmentIntensity = 0.25 + 0.65 * (1 - night);
    // Moonlit, not black: the rocket must still read at night.
    this.renderer.toneMappingExposure = 1 - 0.2 * night;
    dataFloor.value = 0.5 * night + 0.15 * (1 - day) * (1 - night);
    this.sunOff.copy(dir(Math.max(8, elevation)));
    this.sun.position.copy(this.sun.target.position).add(this.sunOff.clone().multiplyScalar(12));
    this.envTarget?.dispose();
    this.envTarget = this.pmrem.fromScene(this.envScene, 0.02);
    this.scene.environment = this.envTarget.texture;
    this.invalidate();
  }

  private resize() {
    const w = this.host.clientWidth || 1;
    const h = this.host.clientHeight || 1;
    this.renderer.setSize(w, h, false);
    this.composer.setSize(w, h);
    this.camera.aspect = w / h;
    for (const g of [this.trails, this.landings]) {
      for (const c of g.children) if ((c as Line2).isLine2) ((c as Line2).material as LineMaterial).resolution.set(w, h);
    }
    this.camera.updateProjectionMatrix();
    this.invalidate();
  }

  /**
   * Director: starts as a ground observer (the range camera) and flies up
   * into a chase shot with the rocket across the screen at 25° from
   * horizontal, filling most of the frame; eases closer as a paused moment
   * nears, and hands the camera to the user while paused. Smoothed in the
   * rocket's frame so the rocket stays in shot at any speed.
   */
  private directorFrame(at: THREE.Vector3, L: number) {
    const d = this.director;
    const k = reduceMotion ? 1 : 1 - Math.exp(-this.frameDt / 0.35);
    // Held: finish flying in first, then hand the camera over.
    const arrived = d.blend >= 1 && this.camera.position.distanceTo(at) < this.directorDist * 1.15;
    if (d.hold && !arrived) {
      d.blend = Math.min(1, d.blend + this.frameDt / 1.2);
      this.invalidate();
    }
    if (d.hold && arrived && d.free) {
      this.lastAt = null;
      // The user orbits; keep the rocket centred and the horizon level.
      this.controls.enabled = true;
      const delta = at.clone().sub(this.controls.target);
      this.controls.target.add(delta);
      this.camera.position.add(delta);
      this.camera.up.lerp(new THREE.Vector3(0, 1, 0), k).normalize();
      return;
    }
    this.controls.enabled = false;
    const e = d.blend * d.blend * (3 - 2 * d.blend);
    // Ground observer: the tracking camera's pose.
    const rangeD = this.rangeCam.distanceTo(at);
    const rangeFov = THREE.MathUtils.clamp(THREE.MathUtils.radToDeg(2 * Math.atan(Math.max(L * 4, 2.2) / 2 / rangeD)), 0.2, 40);
    // Chase: beside the rocket on the observer's side, rolled so the rocket lies at 25°.
    const a = new THREE.Vector3(0, 1, 0).transformDirection(this.rocket!.group.matrixWorld);
    const toCam = this.rangeCam.clone().sub(at);
    const side = toCam.sub(a.clone().multiplyScalar(toCam.dot(a)));
    if (side.lengthSq() < 1e-6) side.set(1, 0, 0);
    side.normalize();
    const fov = 35;
    const aspect = this.camera.aspect || 1.6;
    // Side panels cover about 45 % of the width: fill the open middle.
    const fill = 0.52;
    const dist = Math.max(L * 0.7, ((L * Math.cos(CHASE_TILT)) / fill / (2 * Math.tan(THREE.MathUtils.degToRad(fov / 2)) * aspect)) * (1 - 0.12 * d.close));
    this.directorDist = dist;
    const chaseOff = side.clone().multiplyScalar(dist);
    const back = side; // camera's backward axis (from the rocket towards the camera)
    const v = back.clone().cross(a).normalize();
    const chaseUp = a.clone().multiplyScalar(Math.sin(CHASE_TILT)).add(v.multiplyScalar(Math.cos(CHASE_TILT))).normalize();
    // Blend the two poses, then ease the camera towards it.
    const rangeOff = this.rangeCam.clone().sub(at);
    const wantOff = rangeOff.lerp(chaseOff, e);
    // Carry the camera along with the rocket first (offset from where the
    // rocket was last frame), then ease only the offset: otherwise a fast
    // rocket, or a fast-forward, leaves the camera trailing far behind.
    const off = this.camera.position.clone().sub(this.lastAt ?? at);
    this.lastAt = at.clone();
    if (off.lengthSq() > 1e6 * L * L || !Number.isFinite(off.x)) off.copy(wantOff);
    off.lerp(wantOff, k);
    this.camera.position.copy(at).add(off);
    const wantUp = new THREE.Vector3(0, 1, 0).lerp(chaseUp, e).normalize();
    this.camera.up.lerp(wantUp, k).normalize();
    this.controls.target.copy(at);
    this.camera.lookAt(at);
    // Zoom follows the move directly (in log space, so wide and tele feel alike).
    this.camera.fov = Math.exp(Math.log(rangeFov) + (Math.log(fov) - Math.log(rangeFov)) * e);
    this.camera.updateProjectionMatrix();
  }

  /** Keep drawing frames for `ms` (the scene is only redrawn while something changes). */
  invalidate(ms = 700) {
    this.activeUntil = Math.max(this.activeUntil, performance.now() + ms);
  }

  /** Glow strength: strong for heat, a touch otherwise. */
  setBloom(strength: number) {
    this.bloom.strength = strength;
    this.bloom.enabled = strength > 0.01;
    this.invalidate();
  }

  /** Put a rocket on the pad. `sweep` flies the camera in from a wide shot. */
  setRocket(r: Rocket, sweep: boolean) {
    this.invalidate(1500);
    if (this.rocket) {
      this.carrier.remove(this.rocket.group);
      this.rocket.dispose();
    }
    this.rocket = r;
    const L = r.length;
    // Standing on the rail, base a little above the pad.
    r.group.position.set(0, 0.12, 0);
    this.carrier.position.set(0, 0, 0);
    this.carrier.quaternion.identity();
    this.carrier.add(r.group);
    if (this.rail) this.scene.remove(this.rail);
    this.rail = launcher(Math.max(0.8, L * 1.05), L);
    this.rail.position.set(-(r.radius + 0.012), 0, 0);
    this.scene.add(this.rail);

    // Shadows sized to the rocket.
    const s = Math.max(1.5, L);
    const cam = this.sun.shadow.camera;
    cam.left = -s;
    cam.right = s;
    cam.top = s * 1.6;
    cam.bottom = -s * 0.4;
    cam.near = 0.1;
    cam.far = 40;
    cam.updateProjectionMatrix();
    this.sun.target.position.set(0, L / 2, 0);
    this.sun.position.copy(this.sun.target.position).add(this.sunOff.clone().multiplyScalar(12));

    const { pos: hero, target } = this.heroView();
    if (sweep && !reduceMotion) {
      // One orchestrated move: from a wide shot of the range in to the rocket.
      this.camera.position.copy(hero.clone().sub(target).multiplyScalar(4.5).add(target));
      this.controls.target.copy(target).setY(L * 0.3);
      this.animateCamera(hero, target, 2600);
    } else if (sweep) {
      this.camera.position.copy(hero);
      this.controls.target.copy(target);
    }
    this.controls.minDistance = Math.max(0.05, L * 0.08);
  }

  /**
   * The resting shot: the whole rocket upright in the clear space between
   * the panels, seen three-quarters on with the low sun raking across it.
   */
  heroView(): { pos: THREE.Vector3; target: THREE.Vector3 } {
    const L = this.rocket?.length ?? 1;
    const fov = THREE.MathUtils.degToRad(this.camera.fov);
    // Fit the rocket (and the pad) into about 70 % of the view height.
    const dist = (L * 1.12) / 0.74 / (2 * Math.tan(fov / 2));
    const target = new THREE.Vector3(0, 0.12 + L * 0.47, 0);
    const az = THREE.MathUtils.degToRad(this.heroAzimuth);
    const pos = new THREE.Vector3(Math.sin(az), 0.12, Math.cos(az)).normalize().multiplyScalar(dist).add(target);
    return { pos, target };
  }

  heroAzimuth = 150;

  /** Glide back to the resting shot. */
  toHero(ms = 1200) {
    const { pos, target } = this.heroView();
    this.animateCamera(pos, target, ms);
  }

  /** Smoothly move the camera (one deliberate motion, ease in-out). */
  animateCamera(to: THREE.Vector3, target: THREE.Vector3, ms = 900) {
    if (reduceMotion) {
      this.camera.position.copy(to);
      this.controls.target.copy(target);
      return;
    }
    this.flyTo = {
      from: this.camera.position.clone(),
      to: to.clone(),
      tFrom: this.controls.target.clone(),
      tTo: target.clone(),
      start: performance.now(),
      dur: ms,
    };
  }

  /** Frame a part (or the whole rocket) from the current side. */
  frame(index: number | null) {
    if (!this.rocket) return;
    const box = new THREE.Box3();
    let any = false;
    this.rocket.group.traverse((o) => {
      if ((o as THREE.Mesh).isMesh && (index == null || o.userData.index === index) && o.visible) {
        box.expandByObject(o);
        any = true;
      }
    });
    if (!any) return;
    const c = box.getCenter(new THREE.Vector3());
    const size = box.getSize(new THREE.Vector3()).length();
    const dir = this.camera.position.clone().sub(this.controls.target).normalize();
    const dist = Math.max(size * 2.8, this.rocket.radius * 12);
    this.animateCamera(c.clone().add(dir.multiplyScalar(dist)), c, 800);
  }

  /** Where the pointer's ray passes closest to the rocket's axis, as height along the rocket (m). */
  axisCoord(clientX: number, clientY: number): number | null {
    if (!this.rocket) return null;
    const rect = this.renderer.domElement.getBoundingClientRect();
    this.pointer.set(((clientX - rect.left) / rect.width) * 2 - 1, -((clientY - rect.top) / rect.height) * 2 + 1);
    this.raycaster.setFromCamera(this.pointer, this.camera);
    const g = this.rocket.group.matrixWorld;
    const o = new THREE.Vector3().setFromMatrixPosition(g);
    const u = new THREE.Vector3(0, 1, 0).transformDirection(g);
    const { origin: p, direction: v } = this.raycaster.ray;
    const w = o.clone().sub(p);
    const b = u.dot(v);
    const den = 1 - b * b;
    if (den < 1e-6) return null;
    // Parameter along the axis of the point nearest the ray.
    return (b * w.dot(v) - w.dot(u)) / den;
  }

  pick(clientX: number, clientY: number): Pick | null {
    if (!this.rocket) return null;
    const rect = this.renderer.domElement.getBoundingClientRect();
    this.pointer.set(((clientX - rect.left) / rect.width) * 2 - 1, -((clientY - rect.top) / rect.height) * 2 + 1);
    this.raycaster.setFromCamera(this.pointer, this.camera);
    const hit = this.rocket.choose(this.raycaster.intersectObjects(this.rocket.meshList(), false));
    return hit ? { index: hit.object.userData.index as number, point: hit.point } : null;
  }

  /**
   * Flight paths, one line per branch, in metres (x east, y up, z south),
   * and the exhaust smoke along the powered part of the main branch.
   */
  setTrails(paths: THREE.Vector3[][], colours: string[], smokeUntil = 0) {
    for (const c of [...this.trails.children]) {
      this.trails.remove(c);
      (c as Line2).geometry.dispose();
      ((c as Line2).material as LineMaterial).dispose();
    }
    const add = (p: THREE.Vector3[], colour: string, width: number, opacity: number) => {
      if (p.length < 2) return;
      const g = new LineGeometry();
      g.setPositions(p.flatMap((v) => [v.x, v.y, v.z]));
      const m = new LineMaterial({ color: colour, linewidth: width, transparent: opacity < 1, opacity, worldUnits: false });
      m.resolution.set(this.host.clientWidth, this.host.clientHeight);
      const line = new Line2(g, m);
      line.frustumCulled = false;
      line.userData.count = p.length;
      line.userData.points = p;
      line.userData.main = colour === colours[0] || width > 5;
      this.trails.add(line);
    };
    paths.forEach((p, i) => add(p, colours[i] ?? "#e0480f", i === 0 ? 2.2 : 1.6, i === 0 ? 1 : 0.6));
    if (paths[0] && smokeUntil > 1) add(paths[0].slice(0, smokeUntil), "#f4ece2", 7, 0.55);
  }

  /**
   * Show the trails up to the flight so far: the first `n` points of each,
   * with the main branch (and its smoke) drawn on to `head`, the rocket.
   */
  revealTrails(counts: number[], head?: THREE.Vector3) {
    this.trails.children.forEach((c, i) => {
      const line = c as Line2;
      const total = line.userData.count as number;
      // The smoke line, after the branches, follows the main branch.
      const n = Math.min(total, counts[i] ?? counts[0] ?? 0);
      const attr = line.geometry.getAttribute("instanceStart") as THREE.InterleavedBufferAttribute;
      const buf = attr.data as THREE.InstancedInterleavedBuffer;
      const pts = line.userData.points as THREE.Vector3[];
      // Put back the segment that was stretched to the rocket last frame.
      const prev = line.userData.stretched as number | undefined;
      if (prev != null && prev < total - 1) {
        buf.array[prev * 6 + 3] = pts[prev + 1].x;
        buf.array[prev * 6 + 4] = pts[prev + 1].y;
        buf.array[prev * 6 + 5] = pts[prev + 1].z;
        line.userData.stretched = undefined;
      }
      if (head && line.userData.main && n >= 1 && n < total) {
        const k = n - 1;
        buf.array[k * 6 + 3] = head.x;
        buf.array[k * 6 + 4] = head.y;
        buf.array[k * 6 + 5] = head.z;
        line.userData.stretched = k;
        line.geometry.instanceCount = n;
      } else {
        line.geometry.instanceCount = Math.max(0, n - 1);
      }
      buf.needsUpdate = true;
    });
  }

  /** Start following the rocket for a replay that peaks at `apogee` metres. */
  startFollow(apogee: number) {
    this.follow = true;
    this.invalidate();
    const az = THREE.MathUtils.degToRad(this.heroAzimuth);
    const d = THREE.MathUtils.clamp(apogee * 0.45, 40, 1500);
    this.rangeCam.set(Math.sin(az) * d, 1.6, Math.cos(az) * d);
    this.aim = null;
    this.applyCamMode();
  }

  stopFollow() {
    this.follow = false;
    this.camera.up.set(0, 1, 0);
    this.director = { blend: 0, close: 0, hold: false, free: false };
    this.controls.enabled = true;
    this.camera.fov = 35;
    this.camera.updateProjectionMatrix();
  }

  setCamMode(mode: CamMode) {
    this.camMode = mode;
    this.invalidate();
    if (this.follow) this.applyCamMode();
  }

  private applyCamMode() {
    this.flyTo = null;
    this.camera.up.set(0, 1, 0);
    this.controls.enabled = this.camMode === "chase" || (this.camMode === "director" && this.director.hold);
    if (this.camMode === "chase" && this.rocket) {
      this.camera.fov = 35;
      this.camera.updateProjectionMatrix();
      const L = this.rocket.length;
      const at = this.rocket.group.localToWorld(new THREE.Vector3(0, L / 2, 0));
      this.controls.target.copy(at);
      this.camera.position.copy(at).add(new THREE.Vector3(L * 1.6, L * 0.4, L * 2.2));
    }
  }

  /**
   * Monte Carlo landing map on the playa: a marker where each run came
   * down, the 1σ and 2σ ellipses and the circle holding 95 % of landings
   * for each body, and a line from the pad to the mean point. Null clears.
   */
  /** `field`: radius (m) of the recovery field round the pad, drawn as a ring. */
  setLandings(data: Landings | null, field = 0) {
    this.invalidate(1500);
    for (const c of [...this.landings.children]) {
      this.landings.remove(c);
      c.traverse((o) => {
        const m = o as THREE.Mesh;
        m.geometry?.dispose();
        (m.material as THREE.Material | undefined)?.dispose?.();
      });
    }
    if (!data) return;
    // East is +x, north is -z, as in the flight replay.
    const at = (e: number, n: number, y = 0.03) => new THREE.Vector3(e, y, -n);
    let extent = 30;
    const w = this.host.clientWidth;
    const h = this.host.clientHeight;
    const line = (pts: THREE.Vector3[], colour: string, width: number, opacity = 1, dashed = false) => {
      const g = new LineGeometry();
      g.setPositions(pts.flatMap((v) => [v.x, v.y, v.z]));
      const m = new LineMaterial({ color: colour, linewidth: width, transparent: true, opacity, dashed, dashSize: 6, gapSize: 4, worldUnits: false });
      // Drawn over the ground, never cut by it.
      m.depthTest = false;
      m.resolution.set(w, h);
      const l = new Line2(g, m);
      l.renderOrder = 5;
      if (dashed) l.computeLineDistances();
      this.landings.add(l);
    };
    data.bodies.forEach((b, i) => {
      const colour = BODY_COLOURS[i % BODY_COLOURS.length];
      const pts = data.points.filter((p) => p.body === b.body);
      // Landing markers: small flat discs on the playa.
      const size = Math.max(0.8, b.r95 / 60);
      const disc = new THREE.CylinderGeometry(size, size, 0.05, 16);
      const mat = new THREE.MeshStandardMaterial({ color: colour, emissive: colour, emissiveIntensity: 0.6, roughness: 0.6, depthTest: false });
      const inst = new THREE.InstancedMesh(disc, mat, pts.length);
      inst.renderOrder = 4;
      const m4 = new THREE.Matrix4();
      pts.forEach((p, k) => {
        inst.setMatrixAt(k, m4.makeTranslation(p.east, 0.04, -p.north));
        extent = Math.max(extent, Math.hypot(p.east, p.north));
      });
      this.landings.add(inst);
      // Ellipses: the major axis is a bearing clockwise from north.
      const ellipse = (k: number) => {
        const out: THREE.Vector3[] = [];
        for (let j = 0; j <= 96; j++) {
          const t = (j / 96) * Math.PI * 2;
          const a = Math.cos(t) * b.sigma_major * k;
          const c = Math.sin(t) * b.sigma_minor * k;
          const br = b.major_bearing;
          // Along the bearing: (sin br, cos br) in (east, north).
          const e = a * Math.sin(br) + c * Math.cos(br);
          const n = a * Math.cos(br) - c * Math.sin(br);
          out.push(at(b.mean_east + e, b.mean_north + n, 0.06));
        }
        return out;
      };
      line(ellipse(1), colour, 2.2, 0.95);
      line(ellipse(2), colour, 1.4, 0.6);
      const ring: THREE.Vector3[] = [];
      for (let j = 0; j <= 128; j++) {
        const t = (j / 128) * Math.PI * 2;
        ring.push(at(b.mean_east + Math.cos(t) * b.r95, b.mean_north + Math.sin(t) * b.r95, 0.05));
      }
      line(ring, "#16181d", 1.2, 0.55, true);
      line([at(0, 0, 0.07), at(b.mean_east, b.mean_north, 0.07)], colour, 1.5, 0.8, true);
      // Mean point: a small upright pin.
      const pin = new THREE.Mesh(new THREE.CylinderGeometry(size * 0.25, size * 0.25, size * 6, 8), new THREE.MeshStandardMaterial({ color: colour, emissive: colour, emissiveIntensity: 0.8 }));
      pin.position.copy(at(b.mean_east, b.mean_north, size * 3));
      this.landings.add(pin);
      extent = Math.max(extent, b.mean_range + b.r95);
    });
    if (field > 0) {
      // The recovery field: a pale disc and its edge.
      const disc = new THREE.Mesh(
        new THREE.CircleGeometry(field, 96),
        new THREE.MeshBasicMaterial({ color: "#1f9d45", transparent: true, opacity: 0.1, depthTest: false, depthWrite: false }),
      );
      disc.rotation.x = -Math.PI / 2;
      disc.position.y = 0.02;
      disc.renderOrder = 3;
      this.landings.add(disc);
      const edge: THREE.Vector3[] = [];
      for (let j = 0; j <= 160; j++) {
        const t = (j / 160) * Math.PI * 2;
        edge.push(at(Math.cos(t) * field, Math.sin(t) * field, 0.05));
      }
      line(edge, "#1f9d45", 2.4, 0.9);
      this.landings.add(label("Field edge", at(-field * 0.71, field * 0.71, 0.5), true));
      extent = Math.max(extent, field);
    }
    // The pad, and distance labels on the range rings toward the camera.
    const padRing: THREE.Vector3[] = [];
    const pr = Math.max(2, extent / 60);
    for (let j = 0; j <= 48; j++) {
      const t = (j / 48) * Math.PI * 2;
      padRing.push(at(Math.cos(t) * pr, Math.sin(t) * pr, 0.08));
    }
    line(padRing, "#16181d", 2, 0.95);
    this.landings.add(label("Pad", at(0, 0, pr * 2.5)));
    const step = extent > 900 ? 500 : extent > 350 ? 200 : 100;
    for (let r = step; r <= extent * 1.1; r += step) {
      this.landings.add(label(`${r} m`, at(r * 0.62, -r * 0.785, 0.5), true));
    }
    // Look down on the field from the south-east, high enough to see it all.
    const centre = new THREE.Vector3();
    data.bodies.forEach((b) => centre.add(at(b.mean_east / 2, b.mean_north / 2, 0)));
    if (data.bodies.length) centre.divideScalar(data.bodies.length);
    const d = extent * 2.4;
    this.animateCamera(centre.clone().add(new THREE.Vector3(d * 0.4, d * 0.62, d * 0.7)), centre, 1600);
  }

  showRail(on: boolean) {
    this.invalidate();
    if (this.rail) this.rail.visible = on;
  }

  private tick(now: number) {
    // Frame time, capped so a pause doesn't make the camera jump.
    this.frameDt = Math.min(0.1, Math.max(0, (now - this.lastTick) / 1000));
    this.lastTick = now;
    if (this.flyTo) {
      const k = Math.min(1, (now - this.flyTo.start) / this.flyTo.dur);
      const e = k < 0.5 ? 4 * k * k * k : 1 - Math.pow(-2 * k + 2, 3) / 2;
      this.camera.position.lerpVectors(this.flyTo.from, this.flyTo.to, e);
      this.controls.target.lerpVectors(this.flyTo.tFrom, this.flyTo.tTo, e);
      if (k >= 1) this.flyTo = null;
    }
    const busy = this.onFrame?.(now) === true;
    const active = busy || this.follow || this.flyTo != null || now < this.activeUntil;
    // Idle: nothing moves, so keep the last frame (redraw once a second in case).
    if (!active && now - this.lastRender < 1000) return;
    if (this.follow && this.rocket) {
      const L = this.rocket.length;
      const at = new THREE.Vector3(0, L / 2, 0);
      this.rocket.group.localToWorld(at);
      if (this.camMode !== "director") this.lastAt = null;
      if (this.camMode === "director") {
        this.directorFrame(at, L);
      } else if (this.camMode === "chase") {
        // Keep the rocket centred; the user still orbits around it.
        const delta = at.clone().sub(this.controls.target);
        this.controls.target.add(delta);
        this.camera.position.add(delta);
      } else {
        // Tracking camera: pan to the rocket and zoom so it fills about a
        // quarter of the frame, never wider than a normal lens. Aim and
        // zoom ease towards the rocket, so the shot lags a little behind
        // fast moves (lift-off, ejection) the way a camera operator's does.
        const ease = reduceMotion ? 1 : 1 - Math.exp(-this.frameDt / 0.18);
        const d = this.rangeCam.distanceTo(at);
        const fov = THREE.MathUtils.clamp(THREE.MathUtils.radToDeg(2 * Math.atan((Math.max(L * 4, 2.2) / 2) / d)), 0.2, 40);
        if (!this.aim) {
          this.aim = at.clone();
          this.zoom = fov;
        } else {
          this.aim.lerp(at, ease);
          // Never let the rocket fall out of the shot: cap the lag at a
          // third of the half-frame.
          const want = at.clone().sub(this.rangeCam);
          const have = this.aim.clone().sub(this.rangeCam);
          const lag = have.angleTo(want);
          const cap = THREE.MathUtils.degToRad(this.zoom || fov) / 6;
          if (lag > cap) {
            const q = new THREE.Quaternion().setFromUnitVectors(want.clone().normalize(), have.clone().normalize());
            const part = new THREE.Quaternion().slerp(q, cap / lag);
            this.aim.copy(this.rangeCam).add(want.applyQuaternion(part));
          }
          // Zoom in log space so wide and tele moves feel the same.
          this.zoom = Math.exp(Math.log(this.zoom) + (Math.log(fov) - Math.log(this.zoom)) * ease * 0.6);
        }
        this.camera.position.copy(this.rangeCam);
        this.controls.target.copy(this.aim);
        this.camera.lookAt(this.aim);
        this.camera.fov = this.zoom;
        this.camera.updateProjectionMatrix();
      }
      this.sun.target.position.copy(at);
      this.sun.position.copy(at).add(this.sunOff.clone().multiplyScalar(12));
    }
    if (this.controls.enabled) this.controls.update();
    this.rocket?.updateCut(this.camera);
    this.outline.selectedObjects = this.follow ? [] : (this.rocket?.outlined() ?? []);
    this.outline.enabled = this.outline.selectedObjects.length > 0;
    // Near plane follows the viewing distance, so the depth buffer keeps its
    // precision at the pad (otherwise the stand's feet flicker into the ground).
    const dist = this.camera.position.distanceTo(this.controls.target);
    const near = THREE.MathUtils.clamp(dist * 0.01, 0.005, 5);
    if (Math.abs(near - this.camera.near) / this.camera.near > 0.15) {
      this.camera.near = near;
      this.camera.updateProjectionMatrix();
    }
    const t0 = performance.now();
    this.composer.render();
    this.adaptQuality(this.lastRender ? now - this.lastRender : 16, performance.now() - t0);
    this.lastRender = now;
  }

  /**
   * Drop the resolution a step when frames run slow for a second, and raise
   * it again after a few smooth seconds, so motion stays fluid on any GPU.
   */
  private adaptQuality(gap: number, _cpu: number) {
    if (gap > 100) return; // first frame after idle
    this.frameMs += (gap - this.frameMs) * 0.1;
    if (this.frameMs > 24) {
      this.slowFor += gap;
      this.fastFor = 0;
    } else if (this.frameMs < 14) {
      this.fastFor += gap;
      this.slowFor = 0;
    } else {
      this.slowFor = this.fastFor = 0;
    }
    let q = this.quality;
    if (this.slowFor > 1000 && q < this.ratios.length - 1) q++;
    else if (this.fastFor > 4000 && q > 0) q--;
    if (q !== this.quality) {
      this.quality = q;
      this.slowFor = this.fastFor = 0;
      this.renderer.setPixelRatio(this.ratios[q]);
      this.composer.setPixelRatio(this.ratios[q]);
      this.resize();
    }
  }
}
