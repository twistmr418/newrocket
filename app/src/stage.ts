import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { Line2 } from "three/examples/jsm/lines/Line2.js";
import { LineGeometry } from "three/examples/jsm/lines/LineGeometry.js";
import { LineMaterial } from "three/examples/jsm/lines/LineMaterial.js";
import { Rocket, type RocketOptions } from "./rocket";
import type { Geometry, Landings } from "./types";
import { DetailMaps, timeGpu } from "./gfx/bake";
import { FlightCameras, type CamMode, type Subject } from "./gfx/cameras";
import type { Frame } from "./gfx/shots";
import { fxUniforms, Pipeline } from "./gfx/pipeline";
import { gpuName, loadQuality, PRESETS, saveQuality, tierFor, TIERS, type Gfx, type QualityChoice, type Tier } from "./gfx/quality";
import { filmBearing, filmSide } from "./gfx/shots";
import { LaunchSite, LINE, standHeight } from "./gfx/site";
import { Sky } from "./gfx/sky";
import { Studio } from "./gfx/studio";
import { GHOST_COLOUR, GHOST_FILL } from "./gfx/materials";
import { Terrain } from "./gfx/terrain";

export type { CamMode, Subject };

/** A text label that stays the same size on screen. */
/** A map label: dark type on a small paper chip, as the results' own tags. */
function label(text: string, pos: THREE.Vector3, faint = false): THREE.Sprite {
  const c = document.createElement("canvas");
  const ctx = c.getContext("2d")!;
  const font = `${faint ? 500 : 650} 40px "Mona Sans Variable", sans-serif`;
  ctx.font = font;
  c.width = Math.ceil(ctx.measureText(text).width) + 40;
  c.height = 64;
  ctx.font = font;
  ctx.fillStyle = faint ? "rgba(250,249,245,0.82)" : "#faf9f5";
  ctx.beginPath();
  ctx.roundRect(2, 4, c.width - 4, 56, 10);
  ctx.fill();
  ctx.fillStyle = faint ? "#4a4c55" : "#16181d";
  ctx.fillText(text, 20, 46);
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 4;
  const sp = new THREE.Sprite(new THREE.SpriteMaterial({ map: tex, depthTest: false, sizeAttenuation: false, transparent: true }));
  const hpx = 0.02;
  sp.scale.set((hpx * c.width) / c.height, hpx, 1);
  sp.center.set(0.5, -0.25);
  sp.position.copy(pos);
  sp.renderOrder = 6;
  return sp;
}

/** Categorical colours for landing bodies, in fixed order. */
export const BODY_COLOURS = ["#e0480f", "#2f6fd0", "#0f8a74", "#7a3fb0", "#a87200"];

const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export interface Pick {
  index: number;
  point: THREE.Vector3;
  hit: THREE.Intersection;
}

/** The parts of the scene that depend on the graphics setting. */
interface World {
  gfx: Gfx;
  terrain: Terrain;
  site: LaunchSite;
  pipeline: Pipeline;
}

/** Set to "off" once the user prefers the launch pad for the model. */
const STUDIO_KEY = "nr.studio";
/** The studio's longer lens, and the range's, degrees. */
const LENS = { studio: 24, range: 35 };
/** How far the rocket's nose is raised in the studio, rad. */
const TILT = 0.6;

/** Brightness of the picture, set for sunlit ground at noon. */
const DAY_EXPOSURE = 0.62;

/** The 3D world: sky, ground, launcher, the rocket and the cameras. */
export class Stage {
  readonly renderer: THREE.WebGLRenderer;
  readonly scene = new THREE.Scene();
  /** Smoke and flame, drawn at their own resolution behind the depth of the scene. */
  readonly fx = new THREE.Scene();
  /** Hot air that bends the picture. */
  readonly haze = new THREE.Scene();
  /** Lines and labels, in exact colours over the picture. */
  readonly overlay = new THREE.Scene();
  readonly camera: THREE.PerspectiveCamera;
  readonly controls: OrbitControls;
  readonly sky: Sky;
  readonly wind = new THREE.Vector2();
  /** Depth and size of the picture, for effects that hide behind solid things. */
  readonly fxUniforms = fxUniforms();
  private world!: World;
  details!: DetailMaps;
  private oldDetails: DetailMaps[] = [];
  private studio: Studio | null = null;
  private inStudio = localStorage.getItem(STUDIO_KEY) !== "off";
  private sun: THREE.DirectionalLight;
  private lastSun: [number, number] | null = null;
  /** The sun the launch site asks for. */
  private asked: [number, number] = [52, 160];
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
  /** Called once the camera is placed, before the frame is drawn. */
  onView: (() => void) | null = null;
  /** Called after every drawn frame, for markers pinned to the model. */
  onDrawn: (() => void) | null = null;
  /** Render frames until this time (ms); otherwise only the wind and clouds move. */
  private activeUntil = 0;
  private lastRender = 0;
  /** Frames drawn in each second of continuous motion, latest last. */
  private rates: number[] = [];
  private span = { from: 0, frames: 0 };
  /** Called about once a second while the picture moves: frames a second now, and the fewest since `resetRate`. */
  onRate: ((now: number, least: number) => void) | null = null;
  /** Frame-time average (ms) for the automatic resolution. */
  frameMs = 16;
  private slowFor = 0;
  private wasActive = false;
  /** The resolution changed after a frame was drawn: set it just before the next. */
  private resizeNext = false;
  private fastFor = 0;
  private step = 0;
  private ratios: number[] = [1];
  private choice: QualityChoice;
  /** The scene's own clock, s: drives wind and clouds. */
  private worldTime = 0;
  /** Follow the carrier with the camera (flight replay). */
  follow = false;
  readonly cameras: FlightCameras;
  /** What the flight cameras film; the replay fills it in. */
  subject: Subject | null = null;
  heroAzimuth = 150;
  private lastTick = 0;
  private frameDt = 0;
  private dpr = 1;

  constructor(readonly host: HTMLElement) {
    this.renderer = new THREE.WebGLRenderer({ antialias: false, powerPreference: "high-performance", depth: false, stencil: false });
    this.renderer.outputColorSpace = THREE.LinearSRGBColorSpace;
    this.renderer.toneMapping = THREE.NoToneMapping;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFShadowMap;
    this.renderer.localClippingEnabled = true;
    this.renderer.info.autoReset = false;
    host.append(this.renderer.domElement);

    this.camera = new THREE.PerspectiveCamera(35, 1, 0.01, 9000);
    this.camera.position.set(3, 1.6, 4);

    this.sky = new Sky(this.renderer);
    this.scene.add(this.sky.mesh);
    this.sun = new THREE.DirectionalLight("#ffffff", 1);
    this.sun.castShadow = true;
    this.sun.shadow.bias = -0.0002;
    this.sun.shadow.radius = 2.2;
    this.scene.add(this.sun, this.sun.target, this.carrier);
    this.overlay.add(this.trails, this.landings);

    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.enableDamping = true;
    this.controls.dampingFactor = 0.07;
    this.controls.maxPolarAngle = Math.PI * 0.497;
    this.controls.minDistance = 0.05;
    this.controls.maxDistance = 3000;
    this.controls.zoomSpeed = 2.2;
    this.controls.zoomToCursor = false;
    this.controls.addEventListener("change", () => this.invalidate());
    this.controls.addEventListener("start", () => (this.resting = false));
    this.cameras = new FlightCameras(this.camera, this.controls);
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
    // During a flight, dragging takes hold of the view where the view allows it.
    const grab = () => {
      if (this.follow && this.cameras.grab()) this.controls.enabled = true;
    };
    this.renderer.domElement.addEventListener("pointerdown", grab, { capture: true });
    this.renderer.domElement.addEventListener("wheel", grab, { capture: true, passive: true });
    // Any input may change what is shown: draw for a moment after it.
    for (const ev of ["pointerdown", "pointermove", "pointerup", "wheel", "keydown", "input", "change", "click"]) {
      window.addEventListener(ev, () => this.invalidate(), { passive: true, capture: true });
    }

    this.choice = loadQuality();
    this.build(this.startTier(), true);
    this.setSun(52, 160);
    // Setting a canvas's size empties it, so draw again at once.
    new ResizeObserver(() => {
      if (this.filming) return;
      this.resize();
      this.frameDt = 0;
      if (this.rocket) this.draw(performance.now(), false);
    }).observe(host);
    this.resize();
    this.renderer.setAnimationLoop((t) => this.tick(t));
  }

  // ---------- graphics quality ----------

  get quality(): QualityChoice {
    return this.choice;
  }
  get tier(): Tier {
    return this.world.gfx.tier;
  }
  get gfx(): Gfx {
    return this.world.gfx;
  }
  /** What the graphics card calls itself. */
  get gpu(): string {
    return gpuName(this.renderer.getContext());
  }

  private startTier(): Tier {
    if (this.choice !== "auto") return this.choice;
    const t = tierFor(this.gpu);
    // Some browsers hide the card's name, or give the same one for all: time it.
    if (t === "low") return t;
    const ms = timeGpu(this.renderer);
    return ms > 60 ? "low" : ms > 22 ? "medium" : t;
  }

  /** Change the graphics setting. The caller puts the rocket back, so its surfaces are remade too. */
  setQuality(q: QualityChoice, remember = true) {
    this.choice = q;
    if (remember) saveQuality(q);
    this.build(this.startTier(), true);
    this.resize();
  }

  /** Make everything whose detail depends on the setting. */
  private build(tier: Tier, remakeSurfaces: boolean) {
    const gfx = PRESETS[tier];
    const r = this.renderer;
    if (remakeSurfaces) {
      if (this.details) this.oldDetails.push(this.details);
      this.details = new DetailMaps(r, gfx.textureSize);
    }
    const old = this.world;
    if (old) {
      this.scene.remove(old.terrain.group, old.site.group);
      old.terrain.dispose();
      old.site.dispose();
      old.pipeline.dispose();
    }
    const terrain = new Terrain(r, this.sky.uniforms, this.details, gfx);
    terrain.sunAt(this.sky.uniforms.uSunDir.value);
    terrain.onReady = () => this.invalidate(1500);
    const site = new LaunchSite(this.details, gfx);
    this.world = { gfx, terrain, site, pipeline: new Pipeline(r, gfx, this.fxUniforms) };
    this.scene.add(terrain.group, site.group);
    this.sun.shadow.mapSize.set(gfx.shadowSize, gfx.shadowSize);
    this.sun.shadow.map?.dispose();
    this.sun.shadow.map = null;
    if (this.rocket) this.standRail();
    // Steps the resolution may drop to when frames run slow.
    this.dpr = Math.min(window.devicePixelRatio, gfx.pixelRatio);
    this.ratios = this.choice === "auto" ? [this.dpr, ...[1.5, 1.25, 1, 0.8].filter((x) => x < this.dpr - 0.05)] : [this.dpr];
    this.step = 0;
    this.showStudio();
    this.invalidate(1500);
  }

  /** Settings every rocket on this stage is made with. */
  makeRocket(geo: Geometry, cad?: RocketOptions["cad"], decals?: RocketOptions["decals"]): Rocket {
    return new Rocket(geo, { details: this.details, roundness: this.world.gfx.roundness, cad, decals });
  }

  get air() {
    return this.sky.uniforms;
  }

  // ---------- light ----------

  /** Light the range for a sun at this elevation and azimuth (degrees, clockwise from north; north is -z). */
  setSun(elevation: number, azimuth: number) {
    this.asked = [elevation, azimuth];
    // The recovery area is a map: it is always lit from high up.
    if (this.landings.children.length) elevation = Math.max(elevation, 46);
    if (this.lastSun && Math.abs(this.lastSun[0] - elevation) < 0.05 && Math.abs(this.lastSun[1] - azimuth) < 0.05) return;
    this.lastSun = [elevation, azimuth];
    this.sky.setSun(THREE.MathUtils.degToRad(elevation), THREE.MathUtils.degToRad(azimuth));
    this.world.terrain.sunAt(this.sky.uniforms.uSunDir.value);
    // Photograph the rocket with the sun over the shoulder.
    // (The camera's angle is measured from south.) Of the two sides, the one with the rail behind the rocket.
    const [a, b] = [180 - azimuth + 52, 180 - azimuth - 52];
    this.heroAzimuth = Math.sin(THREE.MathUtils.degToRad(a)) > Math.sin(THREE.MathUtils.degToRad(b)) ? a : b;
    this.invalidate(1500);
  }

  /** The air over the launch site: its height above the sea (m) and the wind there (m/s, x east, z south). */
  setAir(altitude: number, wind: THREE.Vector2) {
    this.sky.setSite(Math.max(0, altitude));
    this.wind.copy(wind);
    this.sky.uniforms.uWind.value.copy(wind);
    this.invalidate(1500);
  }

  /** Photo-studio lighting in place of the launch range. */
  setStudio(on: boolean, remember = false) {
    if (remember) localStorage.setItem(STUDIO_KEY, on ? "on" : "off");
    if (on === this.inStudio) return;
    this.dissolve();
    this.inStudio = on;
    this.showStudio();
    if (!this.follow) {
      const { pos, target } = this.heroView();
      this.camera.position.copy(target).addScaledVector(pos.sub(target), 1.16);
      this.controls.target.copy(target);
      this.toHero(1100);
    }
    this.invalidate(1500);
  }

  /** Fade from the picture on screen now to whatever is drawn next. */
  dissolve(ms = 420) {
    if (reduceMotion || !this.lastRender) return;
    const from = this.renderer.domElement;
    this.draw(performance.now(), false);
    const c = document.createElement("canvas");
    c.width = from.width;
    c.height = from.height;
    c.getContext("2d")!.drawImage(from, 0, 0);
    c.className = "dissolve";
    this.host.append(c);
    c.animate([{ opacity: 1 }, { opacity: 0 }], { duration: ms, easing: "ease-in-out", fill: "forwards" }).finished.then(() => c.remove(), () => c.remove());
    setTimeout(() => c.remove(), ms + 400);
  }

  /** Stand the rocket on the pad, or hold it in the air of the studio, turned about its own middle. */
  private pose() {
    if (this.follow || !this.rocket) return;
    const mid = this.standing + this.rocket.length / 2;
    const az = THREE.MathUtils.degToRad(this.heroAzimuth);
    const q = this.carrier.quaternion.identity();
    // Its nose up and to the right of someone at the resting shot.
    const right = new THREE.Vector3(Math.cos(az), 0, -Math.sin(az));
    if (this.studioOn) q.setFromUnitVectors(new THREE.Vector3(0, 1, 0), right.clone().multiplyScalar(Math.cos(TILT)).setY(Math.sin(TILT)));
    // Down, square to the body, in the rocket's own frame: parts that are laid out go this way.
    this.rocket.setBench(right.clone().multiplyScalar(Math.sin(TILT)).setY(-Math.cos(TILT)).applyQuaternion(q.clone().invert()).setY(0).normalize());
    this.carrier.position.set(0, mid, 0).sub(new THREE.Vector3(0, mid, 0).applyQuaternion(q));
    this.carrier.updateMatrixWorld(true);
  }

  get studioOn(): boolean {
    return this.inStudio && !!this.rocket && !this.follow && !this.landings.children.length;
  }

  private showStudio() {
    this.pose();
    const on = this.studioOn;
    const w = this.world;
    if (on && !this.studio) {
      this.studio = new Studio(this.renderer);
      this.scene.add(this.studio.group);
    }
    if (!this.follow && this.camera.fov !== (on ? LENS.studio : LENS.range)) {
      this.camera.fov = on ? LENS.studio : LENS.range;
      this.camera.updateProjectionMatrix();
    }
    this.sky.mesh.visible = !on;
    w.terrain.group.visible = !on;
    w.site.group.visible = !on;
    if (this.studio) this.studio.group.visible = on;
    if (on && this.rocket) {
      GHOST_COLOUR.value.setRGB(0.09, 0.12, 0.17);
      GHOST_FILL.value = 0.05;
    } else {
      GHOST_COLOUR.value.setRGB(1.15, 1.25, 1.4);
      GHOST_FILL.value = 0.12;
    }
  }

  /** The backdrop's floor, clear of whatever hangs lowest over it. */
  private floor(): number {
    const r = this.rocket!;
    const b = r.bounds(null);
    r.group.updateWorldMatrix(true, false);
    return b.applyMatrix4(r.group.matrixWorld).min.y - Math.max(r.radius * 2, r.length * 0.09);
  }

  private light() {
    const y = this.camera.position.y;
    this.sky.update(y);
    const p = this.world.pipeline;
    if (this.studioOn) {
      this.scene.environment = this.studio!.environment;
      this.scene.environmentIntensity = 0.66;
      this.sun.color.set("#ffffff");
      this.sun.intensity = 1.5;
      p.exposure = 1.02;
      p.vignette = p.foot = 0;
      p.indoors = true;
      this.rocket?.setLight(1.5 / Math.PI + 0.35, 0.62);
      return;
    }
    p.indoors = false;
    this.scene.environment = this.sky.environment;
    this.scene.environmentIntensity = 1;
    const c = this.sky.sunLight;
    const top = Math.max(c.r, c.g, c.b, 1e-4);
    this.sun.color.setRGB(c.r / top, c.g / top, c.b / top);
    this.sun.intensity = top;
    // The eye opens up as the light goes; altitude alone never changes it, so the sky darkens on the way up.
    const e = this.sky.elevation;
    const low = 1 - THREE.MathUtils.smoothstep(e, 0.02, 0.5);
    p.exposure = DAY_EXPOSURE * (1 + low * 0.9) * (1 + 6 * THREE.MathUtils.smoothstep(-e, -0.03, 0.12));
    p.vignette = this.follow ? 0.3 : 0.16;
    // Dark at the foot for the words, but not where the picture is all sky.
    const up = -this.camera.matrixWorld.elements[9];
    p.foot = this.follow ? 0.72 - 0.42 * THREE.MathUtils.smoothstep(up, 0.08, 0.4) : 0;
    this.rocket?.setLight((c.r * 0.3 + c.g * 0.59 + c.b * 0.11) / Math.PI + 0.02, this.follow ? 1 : 0.62, this.follow ? 0.5 : 0.75);
  }

  /** Fit the shadow to what the camera can see of the rocket, or of the pad. */
  private aimShadow() {
    const L = this.rocket?.length ?? 1;
    const s = this.subject;
    const c = new THREE.Vector3();
    let reach = Math.max(1.2, L * (1 + 0.5 * (this.rocket?.exploded ?? 0))) * 0.62;
    if (this.follow && s) {
      const up = s.at.y - L / 2;
      if (up < 12) {
        c.copy(s.at).multiplyScalar(0.5);
        reach = L * 0.7 + up * 0.7 + s.rig * 0.7;
      } else if (this.camera.position.length() < this.camera.position.distanceTo(s.at)) {
        c.set(0, L / 2, 0);
        reach = L;
      } else {
        c.copy(s.at);
        if (s.canopy) c.lerp(s.canopy, 0.5);
        reach = L * 0.62 + s.rig * 0.75;
      }
    } else {
      c.set(0, this.standing + L * 0.5, 0);
      const d = this.camera.position.distanceTo(this.controls.target);
      if (!this.studioOn) reach = Math.max(reach, Math.min(16, d * 0.42));
    }
    // Whole steps, so the shadow's edge doesn't crawl as the size changes.
    reach = Math.pow(1.25, Math.ceil(Math.log(reach) / Math.log(1.25)));
    const dir = this.studioOn ? new THREE.Vector3(-0.4, 0.8, 0.45).applyAxisAngle(new THREE.Vector3(0, 1, 0), THREE.MathUtils.degToRad(this.heroAzimuth)).normalize() : this.sky.uniforms.uSunDir.value.clone();
    if (dir.y < 0.05) dir.setY(0.05).normalize();
    const cam = this.sun.shadow.camera;
    const far = reach * 8;
    if (cam.right !== reach || cam.far !== far) {
      cam.left = cam.bottom = -reach;
      cam.right = cam.top = reach;
      cam.near = 0.05;
      cam.far = far;
      cam.updateProjectionMatrix();
      this.sun.shadow.normalBias = (reach * 2 * 1.4) / this.sun.shadow.mapSize.x;
    }
    this.sun.target.position.copy(c);
    this.sun.position.copy(c).addScaledVector(dir, reach * 4);
    this.studio?.environment && (this.scene.environmentRotation.y = this.studioOn ? THREE.MathUtils.degToRad(this.heroAzimuth) : 0);
  }

  private resize() {
    this.resizeNext = false;
    const w = this.filming?.w ?? (this.host.clientWidth || 1);
    const h = this.filming?.h ?? (this.host.clientHeight || 1);
    const ratio = this.filming ? 1 : this.ratios[this.step];
    this.renderer.setPixelRatio(ratio);
    this.renderer.setSize(w, h, false);
    const k = ratio * this.world.gfx.supersample;
    this.world.pipeline.resize(w * k, h * k);
    this.camera.aspect = w / h;
    if (this.insetNow) this.applyInset();
    for (const g of [this.trails, this.landings]) {
      for (const c of g.children) if ((c as Line2).isLine2) ((c as Line2).material as LineMaterial).resolution.set(w, h);
    }
    this.camera.updateProjectionMatrix();
    if (this.resting && this.studioOn && !this.filming) {
      // The studio shot fits the rocket to the window, so it follows the window.
      const { pos, target } = this.heroView();
      if (this.flyTo) {
        this.flyTo.to.copy(pos);
        this.flyTo.tTo.copy(target);
      } else {
        this.camera.position.copy(pos);
        this.controls.target.copy(target);
      }
    }
    this.invalidate();
  }

  /** Keep drawing frames for `ms` (the scene is only redrawn while something changes). */
  invalidate(ms = 700) {
    this.activeUntil = Math.max(this.activeUntil, performance.now() + ms);
  }

  // ---------- the rocket on its pad ----------

  /** Put a rocket on the pad. `sweep` flies the camera in from a wide shot. */
  setRocket(r: Rocket, sweep: boolean) {
    this.invalidate(1500);
    if (this.rocket) {
      this.carrier.remove(this.rocket.group);
      this.rocket.dispose();
    }
    for (const d of this.oldDetails.splice(0)) d.dispose();
    this.rocket = r;
    const L = r.length;
    // Standing on the rail, base a little above the pad.
    r.group.position.set(0, this.standing, 0);
    this.carrier.add(r.group);
    this.pose();
    this.standRail();
    this.showStudio();
    if (this.inPaint) this.dress(true);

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
    if (sweep) this.resting = true;
    this.controls.minDistance = Math.max(0.03, L * 0.02);
  }

  /** How high the pad holds the rocket's back end, m. */
  get standing(): number {
    return standHeight(this.rocket?.length ?? 1.477);
  }

  private standRail() {
    const r = this.rocket!;
    const L = r.length;
    // Rail buttons, or a lug, hold the airframe about this far off the rail.
    this.world.site.build(this.standing + L * 1.32, L, -(r.radius + 0.012));
    this.world.site.lean(this.leanQ);
  }

  private leanQ = new THREE.Quaternion();
  /** Lean the rail to the launch angle. */
  leanRail(q: THREE.Quaternion) {
    this.leanQ.copy(q);
    this.world.site.lean(q);
    this.invalidate();
  }

  /**
   * The resting shot: the whole rocket upright in the clear space between
   * the panels, seen three-quarters on.
   */
  heroView(): { pos: THREE.Vector3; target: THREE.Vector3 } {
    if (this.studioOn && this.rocket) {
      const az = THREE.MathUtils.degToRad(this.heroAzimuth - 16);
      const up = THREE.MathUtils.degToRad(13);
      return this.fit(null, new THREE.Vector3(Math.sin(az) * Math.cos(up), Math.sin(up), Math.cos(az) * Math.cos(up)), 0.86)!;
    }
    const L = this.rocket?.length ?? 1;
    const fov = THREE.MathUtils.degToRad(this.camera.fov);
    // Fit the rocket (and the pad) into about 70 % of the view height.
    const dist = (L * 1.12) / 0.74 / (2 * Math.tan(fov / 2));
    const target = new THREE.Vector3(0, this.standing + L * 0.47, 0);
    const az = THREE.MathUtils.degToRad(this.heroAzimuth);
    const pos = new THREE.Vector3(Math.sin(az), 0.12, Math.cos(az)).normalize().multiplyScalar(dist).add(target);
    return { pos, target };
  }

  /** The camera is at the resting shot, or on its way there, and nobody has moved it since. */
  private resting = false;
  /** Glide back to the resting shot. */
  toHero(ms = 1200) {
    const { pos, target } = this.heroView();
    this.animateCamera(pos, target, ms);
    this.resting = true;
  }

  private filming: { w: number; h: number } | null = null;

  /** Hold the live view and draw at a film's size instead, frame by frame. Call the result to go back. */
  beginFilm(w: number, h: number): () => void {
    const inset = this.insetWant;
    this.filming = { w, h };
    this.insetWant = this.insetNow = 0;
    this.camera.clearViewOffset();
    this.renderer.setAnimationLoop(null);
    this.resize();
    this.renderer.domElement.classList.add("filming");
    return () => {
      this.filming = null;
      this.insetWant = inset;
      this.renderer.domElement.classList.remove("filming");
      this.resize();
      this.lastTick = performance.now();
      this.renderer.setAnimationLoop((t) => this.tick(t));
    };
  }

  /** One film frame, `dt` seconds after the last. */
  filmFrame(dt: number) {
    this.frameDt = dt;
    this.rocket?.update(dt);
    this.draw(performance.now(), false);
  }

  private insetWant = 0;
  private insetNow = 0;
  /** Keep the subject in the middle of what a panel `px` wide on the left leaves free. */
  setInset(px: number) {
    if (px === this.insetWant) return;
    this.insetWant = px;
    if (this.resting && this.studioOn) this.toHero(500);
    this.invalidate(900);
  }
  private shiftView(dt: number) {
    if (this.insetNow === this.insetWant && (this.insetNow === 0) === !this.camera.view?.enabled) return;
    const k = reduceMotion ? 1 : 1 - Math.exp(-dt / 0.16);
    this.insetNow += (this.insetWant - this.insetNow) * k;
    if (Math.abs(this.insetNow - this.insetWant) < 0.4) this.insetNow = this.insetWant;
    this.applyInset();
  }
  private applyInset() {
    const [w, h] = [this.host.clientWidth || 1, this.host.clientHeight || 1];
    if (this.insetNow) this.camera.setViewOffset(w, h, -this.insetNow / 2, 0, w, h);
    else this.camera.clearViewOffset();
  }

  /** Whether the line the rocket flew is drawn. */
  pathOn = true;

  /** The view as a picture, `k` times as sharp as the screen. */
  async picture(k: number): Promise<Blob | null> {
    const was = this.ratios;
    const step = this.step;
    const most = this.renderer.capabilities.maxTextureSize;
    const ratio = Math.min(this.ratios[0] * k, most / Math.max(this.host.clientWidth, this.host.clientHeight));
    this.ratios = [ratio];
    this.step = 0;
    this.resize();
    this.frameDt = 0;
    this.draw(performance.now(), false);
    const c = this.renderer.domElement;
    const flat = document.createElement("canvas");
    flat.width = c.width;
    flat.height = c.height;
    flat.getContext("2d")!.drawImage(c, 0, 0);
    this.ratios = was;
    this.step = step;
    this.resize();
    this.draw(performance.now(), false);
    return new Promise((done) => flat.toBlob(done, "image/png"));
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
    this.invalidate(ms + 200);
  }

  /** Frame a part (or the whole rocket) from the current side. */
  frame(index: number | null) {
    if (!this.rocket || this.follow) return;
    this.resting = false;
    const v = this.fit(index, this.camera.position.clone().sub(this.controls.target).normalize(), index == null ? 0.82 : 0.62);
    if (v) this.animateCamera(v.pos, v.target, 900);
  }

  /** Where to stand, looking along `dir`, for a part (or all) to fill a share of the picture. */
  private fit(index: number | null, dir: THREE.Vector3, share: number): { pos: THREE.Vector3; target: THREE.Vector3 } | null {
    const r = this.rocket!;
    const box = r.bounds(index);
    if (box.isEmpty()) return null;
    r.group.updateWorldMatrix(true, false);
    const target = box.getCenter(new THREE.Vector3()).applyMatrix4(r.group.matrixWorld);
    const side = new THREE.Vector3(0, 1, 0).cross(dir).normalize();
    const over = dir.clone().cross(side);
    const v = Math.tan(THREE.MathUtils.degToRad(this.camera.fov) / 2) * share;
    const h = v * this.camera.aspect * (1 - this.insetWant / (this.host.clientWidth || 1));
    let dist = 0;
    for (let i = 0; i < 8; i++) {
      const p = new THREE.Vector3(i & 1 ? box.max.x : box.min.x, i & 2 ? box.max.y : box.min.y, i & 4 ? box.max.z : box.min.z).applyMatrix4(r.group.matrixWorld).sub(target);
      dist = Math.max(dist, p.dot(dir) + Math.max(Math.abs(p.dot(side)) / h, Math.abs(p.dot(over)) / v));
    }
    dist = Math.max(dist, r.radius * 5);
    return { pos: target.clone().addScaledVector(dir, dist), target };
  }

  private aimRay(clientX: number, clientY: number) {
    const rect = this.renderer.domElement.getBoundingClientRect();
    this.pointer.set(((clientX - rect.left) / rect.width) * 2 - 1, -((clientY - rect.top) / rect.height) * 2 + 1);
    this.raycaster.setFromCamera(this.pointer, this.camera);
  }

  /** Where the pointer's ray passes closest to the rocket's axis, as height along the rocket (m). */
  axisCoord(clientX: number, clientY: number): number | null {
    if (!this.rocket) return null;
    this.aimRay(clientX, clientY);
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
    this.aimRay(clientX, clientY);
    const hit = this.rocket.choose(this.raycaster.intersectObjects(this.rocket.meshList(), false));
    return hit ? { index: hit.object.userData.index as number, point: hit.point, hit } : null;
  }

  /** Where a point in the world falls on the page, or null when it is behind the camera. */
  toScreen(p: THREE.Vector3): { x: number; y: number } | null {
    const v = p.clone().project(this.camera);
    if (v.z > 1 || v.z < -1) return null;
    return { x: (v.x * 0.5 + 0.5) * this.host.clientWidth, y: (0.5 - v.y * 0.5) * this.host.clientHeight };
  }

  /** Overlay lines pass behind the rocket and the hills. */
  private hideBehindScene(m: LineMaterial) {
    Object.assign(m.uniforms, this.fxUniforms);
    m.fragmentShader = m.fragmentShader
      .replace("void main() {", `uniform sampler2D uDepth; uniform vec2 uFxSize;
        void main() {
          if (texture2D(uDepth, gl_FragCoord.xy / uFxSize).r < gl_FragCoord.z - 0.00001) discard;`);
  }

  /**
   * Flight paths, one line per branch, in metres (x east, y up, z south).
   */
  setTrails(paths: THREE.Vector3[][], colours: string[]) {
    for (const c of [...this.trails.children]) {
      this.trails.remove(c);
      (c as Line2).geometry.dispose();
      ((c as Line2).material as LineMaterial).dispose();
    }
    const add = (p: THREE.Vector3[], colour: string, width: number, opacity: number) => {
      if (p.length < 2) return;
      const g = new LineGeometry();
      g.setPositions(p.flatMap((v) => [v.x, v.y, v.z]));
      const m = new LineMaterial({ color: colour, linewidth: width, transparent: true, opacity, worldUnits: false, depthTest: false, depthWrite: false });
      m.resolution.set(this.host.clientWidth, this.host.clientHeight);
      this.hideBehindScene(m);
      const line = new Line2(g, m);
      line.frustumCulled = false;
      line.userData.count = p.length;
      line.userData.points = p;
      line.userData.main = colour === colours[0];
      this.trails.add(line);
    };
    paths.forEach((p, i) => add(p, colours[i] ?? "#e0480f", i === 0 ? 1.5 : 1.3, i === 0 ? 0.4 : 0.35));
  }

  /**
   * Show the trails up to the flight so far: the first `n` points of each,
   * with the main branch drawn on to `head`, the rocket.
   */
  revealTrails(counts: number[], head?: THREE.Vector3) {
    this.trails.children.forEach((c, i) => {
      const line = c as Line2;
      const total = line.userData.count as number;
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

  // ---------- flight ----------

  /** Start following the rocket for a replay that peaks at `apogee` metres. */
  startFollow(apogee: number) {
    this.follow = true;
    this.flyTo = null;
    this.invalidate();
    const az = THREE.MathUtils.degToRad(this.heroAzimuth);
    const d = THREE.MathUtils.clamp(apogee * 0.3, 40, 700);
    this.cameras.start(new THREE.Vector3(Math.sin(az) * d, 1.6, Math.cos(az) * d));
    this.showStudio();
  }

  stopFollow() {
    this.follow = false;
    this.subject = null;
    this.camera.up.set(0, 1, 0);
    this.cameras.director = { blend: 0, close: 0, hold: false, free: false };
    this.controls.enabled = true;
    this.camera.fov = 35;
    this.camera.updateProjectionMatrix();
    this.leanRail(new THREE.Quaternion());
    this.showRail(true);
    this.showStudio();
  }

  get director() {
    return this.cameras.director;
  }
  get camMode(): CamMode {
    return this.cameras.mode;
  }
  /** The frame of the film the cinematic camera shows, or null between its shots. */
  setFrame(f: Frame | null) {
    this.cameras.frame = f;
  }
  private inPaint = false;
  /** Paint the rocket for its flight, lettering towards the lit side, or take the paint off. */
  dress(on: boolean) {
    const s = this.sky.uniforms.uSunDir.value;
    const width = Math.min(this.renderer.capabilities.maxTextureSize, { low: 2048, medium: 4096, high: 8192, ultra: 8192, cinematic: 8192 }[this.tier]);
    this.inPaint = on;
    if (on) {
      // Park the crowd where the camera on the airframe looks out over them.
      const by = Math.atan2(LINE.y, LINE.x) - (filmBearing(s) - filmSide(s));
      this.world.site.line.rotation.y = by;
      this.world.terrain.turnLine(by);
    }
    this.rocket?.setLivery(on, filmBearing(s) + filmSide(s) * 0.35, width);
    this.invalidate();
  }
  setCamMode(mode: CamMode) {
    this.cameras.setMode(mode, this.follow);
    this.invalidate();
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
    if (!data) {
      this.setSun(...this.asked);
      this.showStudio();
      return;
    }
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
      const mat = new THREE.MeshBasicMaterial({ color: colour, depthTest: false, transparent: true, opacity: 0.85 });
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
      const pin = new THREE.Mesh(new THREE.CylinderGeometry(size * 0.25, size * 0.25, size * 6, 8), new THREE.MeshBasicMaterial({ color: colour, depthTest: false }));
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
    this.showStudio();
    this.setSun(...this.asked);
  }

  showRail(on: boolean) {
    this.invalidate();
    this.world.site.group.visible = on && !this.studioOn;
  }

  /** The launch pad and what stands round it. */
  get site(): LaunchSite {
    return this.world.site;
  }
  get terrain(): Terrain {
    return this.world.terrain;
  }

  // ---------- frames ----------

  private tick(now: number) {
    // Frame time, capped so a pause doesn't make the camera jump.
    this.frameDt = Math.min(0.1, Math.max(0, (now - this.lastTick) / 1000));
    this.lastTick = now;
    if (this.flyTo) {
      const k = Math.min(1, (now - this.flyTo.start) / this.flyTo.dur);
      const e = THREE.MathUtils.smootherstep(k, 0, 1);
      // Along the arc round the target, not straight through the rocket.
      const { from, to, tFrom, tTo } = this.flyTo;
      this.controls.target.lerpVectors(tFrom, tTo, e);
      const a = new THREE.Spherical().setFromVector3(from.clone().sub(tFrom));
      const b = new THREE.Spherical().setFromVector3(to.clone().sub(tTo));
      let turn = b.theta - a.theta;
      turn -= Math.PI * 2 * Math.round(turn / (Math.PI * 2));
      const s = new THREE.Spherical(Math.exp(Math.log(a.radius) + (Math.log(b.radius) - Math.log(a.radius)) * e), a.phi + (b.phi - a.phi) * e, a.theta + turn * e);
      this.camera.position.setFromSpherical(s).add(this.controls.target);
      if (k >= 1) this.flyTo = null;
    }
    const busy = this.onFrame?.(now) === true;
    const moving = this.rocket?.update(this.frameDt) === true;
    if (moving && this.studioOn) {
      const g = this.studio!.group.position;
      g.y += (this.floor() - g.y) * (1 - Math.exp(-this.frameDt / 0.2));
    }
    const active = busy || moving || this.follow || this.flyTo != null || now < this.activeUntil;
    if (!active) {
      this.wasActive = false;
      // Nothing is happening: let the wind and clouds move at half rate while the
      // window is in front, and otherwise keep the last picture.
      const alive = this.tier !== "low" && !reduceMotion && document.hasFocus();
      if (now - this.lastRender < (alive ? 32 : 1000)) return;
    }
    this.draw(now, active);
  }

  /** Draw one frame. */
  draw(now: number, active = true) {
    if (this.resizeNext) this.resize();
    const dt = this.frameDt;
    this.worldTime += Math.min(dt, 0.1);
    this.sky.uniforms.uTime.value = this.worldTime;
    this.shiftView(dt);
    this.cameras.sun.copy(this.sky.uniforms.uSunDir.value);
    if (this.follow && this.subject) this.cameras.update(dt, this.subject, this.camera.aspect);
    else if (this.controls.enabled) this.controls.update();
    if (this.camera.position.y < 0.05 && !this.studioOn) this.camera.position.y = 0.05;
    this.camera.updateMatrixWorld();
    this.rocket?.updateCut(this.camera);

    const w = this.world;
    w.terrain.uniforms.uRings.value = this.landings.children.length ? 1 : 0;
    // Near plane follows the viewing distance, so depth keeps its precision.
    const dist = this.camera.position.distanceTo(this.controls.target);
    // Through a long lens from far off nothing close by is in the picture, and a
    // near plane further out keeps a thin tube's faces apart.
    const lens = this.follow ? 1 - THREE.MathUtils.smoothstep(this.camera.fov, 5, 16) : 0;
    const near = Math.max(THREE.MathUtils.clamp(dist * 0.01, 0.004, this.follow ? 2 : 5), dist * 0.15 * lens);
    if (Math.abs(near - this.camera.near) / this.camera.near > 0.15) {
      this.camera.near = near;
      this.camera.updateProjectionMatrix();
    }
    this.light();
    this.onView?.();
    this.aimShadow();
    // Clouds drift with the wind aloft.
    if (!this.studioOn) {
      if (w.site.group.visible) w.site.animate(this.worldTime, this.wind);
    }
    if (this.studioOn) {
      const box = this.rocket!.bounds(null);
      this.rocket!.group.updateWorldMatrix(true, false);
      const size = box.applyMatrix4(this.rocket!.group.matrixWorld).getSize(new THREE.Vector3());
      this.studio!.cast(this.renderer, this.scene, box.getCenter(new THREE.Vector3()).setY(this.floor()), Math.max(size.x, size.y, size.z) * 0.72);
    }
    const p = w.pipeline;
    // The path is drawn where it helps to follow the flight, not over the filmed views.
    const climbing = this.camMode === "director" && this.subject != null && this.subject.time < this.subject.apogee;
    this.trails.visible = !this.follow || (this.pathOn && !climbing && !["cinematic", "range", "onboard", "chase"].includes(this.camMode));
    p.outlineOn = !this.follow && (this.rocket?.outlined().length ?? 0) > 0;
    p.aoRadius = THREE.MathUtils.clamp((this.rocket?.radius ?? 0.05) * 2, 0.03, 0.25);
    this.renderer.info.reset();
    p.render(this.scene, this.camera, this.fx.children.some((c) => c.visible) ? this.fx : null, w.gfx.distortion && this.haze.children.some((c) => c.visible) ? this.haze : null, this.trails.children.length || this.landings.children.length ? this.overlay : null);
    this.onDrawn?.();
    // Only frames that follow straight on from another tell how fast it runs.
    if (active && this.wasActive) this.countFrame(now);
    else this.span = { from: now, frames: 0 };
    if (active && this.wasActive) this.adapt(Math.min(now - this.lastRender, 400));
    this.wasActive = active;
    this.lastRender = now;
  }

  resetRate() {
    this.rates = [];
    this.span = { from: performance.now(), frames: 0 };
  }

  private countFrame(now: number) {
    const s = this.span;
    s.frames++;
    if (now - s.from < 1000) return;
    this.rates.push((s.frames * 1000) / (now - s.from));
    this.span = { from: now, frames: 0 };
    this.onRate?.(this.rates[this.rates.length - 1], Math.min(...this.rates.slice(-120)));
  }

  /**
   * In auto: drop the resolution a step when frames run slow for a second,
   * then a whole quality level when that isn't enough, and raise the
   * resolution again after a few smooth seconds.
   */
  private adapt(gap: number) {
    if (this.choice !== "auto") return;
    this.frameMs += (gap - this.frameMs) * 0.1;
    if (this.frameMs > 21) {
      this.slowFor += gap;
      this.fastFor = 0;
    } else if (this.frameMs < 14) {
      this.fastFor += gap;
      this.slowFor = 0;
    } else {
      this.slowFor = this.fastFor = 0;
    }
    let q = this.step;
    if (this.slowFor > 1000 && q < this.ratios.length - 1) q++;
    else if (this.slowFor > 1500) {
      const t = TIERS.indexOf(this.tier);
      this.slowFor = this.fastFor = 0;
      if (t > 0) {
        this.build(TIERS[t - 1], false);
        this.resizeNext = true;
        this.frameMs = 16;
      }
      return;
    } else if (this.fastFor > 4000 && q > 0) q--;
    if (q !== this.step) {
      this.step = q;
      this.slowFor = this.fastFor = 0;
      this.frameMs = 16;
      this.resizeNext = true;
    }
  }
}
