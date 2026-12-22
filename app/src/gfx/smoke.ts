import * as THREE from "three";
import { bakePuffs } from "./bake";
import { AERIAL, SKY_LOOKUP } from "./glsl";
import type { FxUniforms } from "./pipeline";
import type { AirUniforms } from "./sky";

/** One puff, fixed when the flight is loaded. Where it is and how it looks follow from the flight time alone. */
export interface Puff {
  /** Where and when it was given off. */
  p: THREE.Vector3;
  t: number;
  /** How far its own speed carries it, m, and how quickly that dies away, s. */
  push: THREE.Vector3;
  tau: number;
  /** Radius when new, and growth: r = r0 + grow · age^0.55. */
  r0: number;
  grow: number;
  /** Optical mass, m²: spread over a wider puff it hides less. */
  mass: number;
  life: number;
  colour: [number, number, number];
  /** Upward speed while warm, m/s. */
  rise: number;
  /** Length it is drawn out over while new, m. */
  streak: number;
}

const TEXELS = 5;
const ROW = 256;

/**
 * Smoke and dust. Every puff's path is a formula of the time since it was
 * given off (its own push, the wind, warmth, and turbulence shared with its
 * neighbours), so the flight can be paused, scrubbed or run backwards.
 */
export class Smoke {
  readonly mesh: THREE.Mesh;
  private data: THREE.DataTexture;
  private n: number;
  private order: THREE.InstancedBufferAttribute;
  private depth: Float32Array;
  private sprites: ReturnType<typeof bakePuffs>;
  readonly uniforms: Record<string, THREE.IUniform>;

  constructor(renderer: THREE.WebGLRenderer, private puffs: Puff[], air: AirUniforms, fx: FxUniforms, private windAt: (h: number) => THREE.Vector2, cell: number) {
    const n = (this.n = puffs.length);
    const rows = Math.max(1, Math.ceil(n / ROW));
    const d = new Float32Array(ROW * TEXELS * rows * 4);
    // Not an even sequence: that would show up as beads along the trail.
    let state = 9241;
    const seed = () => (state = (state * 16807) % 2147483647) / 2147483647;
    puffs.forEach((q, i) => {
      const o = (Math.floor(i / ROW) * ROW * TEXELS + (i % ROW) * TEXELS) * 4;
      const w = windAt(q.p.y);
      d.set([q.p.x, q.p.y, q.p.z, q.t, q.push.x, q.push.y, q.push.z, q.tau, q.r0, q.grow, q.mass, q.life, ...q.colour, seed(), q.rise, q.streak, w.x, w.y], o);
    });
    this.data = new THREE.DataTexture(d, ROW * TEXELS, rows, THREE.RGBAFormat, THREE.FloatType);
    this.data.needsUpdate = true;
    this.sprites = bakePuffs(renderer, cell);
    this.depth = new Float32Array(n);
    const g = new THREE.InstancedBufferGeometry();
    g.setAttribute("position", new THREE.BufferAttribute(new Float32Array([-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0]), 3));
    g.setIndex([0, 1, 2, 0, 2, 3]);
    this.order = new THREE.InstancedBufferAttribute(new Float32Array(n), 1);
    this.order.setUsage(THREE.DynamicDrawUsage);
    g.setAttribute("aId", this.order);
    g.instanceCount = 0;
    this.uniforms = {
      ...air, ...fx,
      uData: { value: this.data }, uPos: { value: this.sprites.pos }, uNeg: { value: this.sprites.neg }, uT: { value: 0 }, uAmb: { value: new THREE.Color() },
      uFlame: { value: new THREE.Vector3() }, uFlameCol: { value: new THREE.Color(0, 0, 0) }, uPx: { value: 0.001 }, uFresh: { value: 0.03 },
    };
    const m = new THREE.ShaderMaterial({
      uniforms: this.uniforms, transparent: true, depthTest: false, depthWrite: false, toneMapped: false,
      blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor, blendSrcAlpha: THREE.OneFactor, blendDstAlpha: THREE.OneMinusSrcAlphaFactor,
      vertexShader: `
        precision highp sampler2D;
        attribute float aId; uniform sampler2D uData; uniform float uT; uniform vec3 uFlame; uniform vec3 uFlameCol; uniform float uPx; uniform float uFresh;
        varying vec2 vC; varying vec2 vUvS; varying float vA; varying vec3 vCol; varying vec3 vL; varying float vZ; varying float vR; varying vec3 vIn; varying vec3 vTr; varying vec3 vGlow; varying float vFwd; varying vec2 vK;
        ${SKY_LOOKUP} ${AERIAL}
        vec4 tx(int k){ int i = int(aId+0.5); return texelFetch(uData,ivec2((i%${ROW})*${TEXELS}+k,i/${ROW}),0); }
        void main(){
          vec4 a = tx(0), b = tx(1), c = tx(2), e = tx(3), w = tx(4); float age = uT-a.w; vA = 0.0;
          gl_Position = vec4(2.0,2.0,2.0,1.0); if (age < 0.0 || age > c.w) return;
          float seed = e.w; vec3 p = a.xyz+b.xyz*(1.0-exp(-age/b.w));
          p.xz += w.zw*(age-0.8*(1.0-exp(-age/0.8))); p.y += w.x*3.5*(1.0-exp(-age/3.5));
          // Turbulence: eddies of three sizes that carry neighbouring puffs together, stronger with age.
          float g = pow(age,0.75); vec3 q = a.xyz;
          p += g*(0.20*vec3(sin(q.y*0.31+q.x*0.7+age*0.23),0.5*sin(q.x*0.9+q.z*0.8+1.3),cos(q.y*0.27+q.z*0.6+age*0.19+2.0))
                 +0.13*vec3(sin(q.y*1.13+4.0+age*0.41),0.6*cos(q.y*0.93+q.x*2.0),cos(q.y*1.21+1.0-age*0.37))
                 +0.10*(vec3(fract(seed*17.0),fract(seed*31.0),fract(seed*53.0))-0.5)*2.0);
          float r = c.x+c.y*pow(age,0.55);
          p.y = max(p.y,r*0.30);
          vec4 v = viewMatrix*vec4(p,1.0); vZ = -v.z; if (vZ < 0.05) return;
          float r1 = max(r,vZ*uPx*0.7);
          float roll = seed*6.2831853+(fract(seed*7.0)-0.5)*0.5*age/(1.0+age*0.25); float cr = cos(roll), sr = sin(roll);
          vec2 k = position.xy; vC = k;
          // Drawn out along its path while new.
          vec3 ax = (viewMatrix*vec4(normalize(b.xyz+vec3(0.0,1e-4,0.0)),0.0)).xyz; float len = max(w.y*exp(-age*0.7),r1); vec2 ad = ax.xy; float al = length(ad); ad = al > 1e-4 ? ad/al : vec2(0.0,1.0);
          vec2 o = k*r1; o += ad*dot(k,ad)*(mix(r1,max(len,r1),al)-r1); v.xy += o;
          gl_Position = projectionMatrix*v;
          vec2 kr = vec2(cr*k.x+sr*k.y,-sr*k.x+cr*k.y); vK = kr; float cell = floor(fract(seed*3.7)*16.0); vUvS = (vec2(mod(cell,4.0),floor(cell/4.0))+kr*0.5+0.5)*0.25;
          vec3 l = (viewMatrix*vec4(uSunDir,0.0)).xyz; vL = vec3(cr*l.x+sr*l.y,-sr*l.x+cr*l.y,l.z);
          float a1 = age/c.w; vA = (1.0-exp(-c.z/(r*max(len,r))))*(1.0-smoothstep(0.55,1.0,a1))*smoothstep(0.0,uFresh,age)*min(1.0,(r/r1)*(r/r1));
          vR = r1; vCol = e.rgb; vec3 n = aerial(vec3(0.0),p,cameraPosition); vIn = n; vTr = aerial(vec3(1.0),p,cameraPosition)-n;
          vec3 fd = p-uFlame; vGlow = uFlameCol/(1.0+dot(fd,fd)*9.0);
          vFwd = pow(max(dot(normalize(p-cameraPosition),uSunDir),0.0),5.0);
        }`,
      fragmentShader: `
        varying vec2 vC; varying vec2 vUvS; varying float vA; varying vec3 vCol; varying vec3 vL; varying float vZ; varying float vR; varying vec3 vIn; varying vec3 vTr; varying vec3 vGlow; varying float vFwd; varying vec2 vK;
        uniform sampler2D uPos; uniform sampler2D uNeg; uniform sampler2D uDepth; uniform vec2 uFxSize; uniform float uNear; uniform float uFar; uniform vec3 uSunColour; uniform vec3 uAmb;
        void main(){
          vec2 ek = abs(vK); float em = max(ek.x,ek.y); if (vA < 0.002 || em > 0.99) discard;
          vec4 a = texture2D(uPos,vUvS); if (a.a < 0.004) discard; vec4 b = texture2D(uNeg,vUvS);
          float d = texture2D(uDepth,gl_FragCoord.xy/uFxSize).r; float z = d >= 1.0 ? 1e9 : uNear*uFar/(uFar-d*(uFar-uNear));
          float al = a.a*vA*clamp((z-vZ)/(vR*0.55)+0.12,0.0,1.0)*step(0.0,z-vZ+vR*0.07)*smoothstep(0.05,0.6,vZ); if (al < 0.002) discard;
          vec3 l2 = vL*vL; float lit = dot(l2,mix(b.rgb,a.rgb,step(vec3(0.0),vL)));
          vec3 c = uSunColour*(lit*0.34+vFwd*(1.0-a.a*0.7)*0.55)+uAmb*(0.55+0.45*a.g);
          c = c*vCol+vGlow*(0.35+0.65*b.g); c = c*vTr+vIn;
          gl_FragColor = vec4(c*al,al); }`,
    });
    this.mesh = new THREE.Mesh(g, m);
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = 1;
  }

  /** Farthest first, by a quick bucket sort. */
  update(t: number, cam: THREE.PerspectiveCamera, height: number) {
    this.uniforms.uT.value = t;
    this.uniforms.uPx.value = (2 * Math.tan(THREE.MathUtils.degToRad(cam.fov / 2))) / height;
    const c = this.uniforms.uSunColour.value as THREE.Color;
    (this.uniforms.uAmb.value as THREE.Color).setRGB(c.r * 0.085 + 0.012, c.g * 0.1 + 0.015, c.b * 0.13 + 0.025);
    const e = cam.matrixWorldInverse.elements;
    let live = 0;
    let [lo, hi] = [Infinity, -Infinity];
    const ids = this.ids;
    for (let i = 0; i < this.n; i++) {
      const q = this.puffs[i];
      const age = t - q.t;
      if (age < 0 || age > q.life) continue;
      const w = this.winds[i] ?? (this.winds[i] = this.windAt(q.p.y));
      const k = 1 - Math.exp(-age / q.tau);
      const a = Math.max(0, age - 0.8);
      const z = -(e[2] * (q.p.x + q.push.x * k + w.x * a) + e[6] * (q.p.y + q.push.y * k) + e[10] * (q.p.z + q.push.z * k + w.y * a) + e[14]);
      this.depth[live] = z;
      ids[live++] = i;
      if (z < lo) lo = z;
      if (z > hi) hi = z;
    }
    const B = 512;
    const count = this.counts.fill(0);
    const k = (B - 1) / Math.max(1e-6, Math.log1p(Math.max(0, hi - lo)));
    const key = (z: number) => B - 1 - Math.floor(Math.log1p(z - lo) * k);
    for (let i = 0; i < live; i++) count[key(this.depth[i])]++;
    for (let b = 1; b < B; b++) count[b] += count[b - 1];
    const out = this.order.array as Float32Array;
    for (let i = live - 1; i >= 0; i--) out[--count[key(this.depth[i])]] = ids[i];
    this.order.needsUpdate = true;
    this.order.clearUpdateRanges();
    this.order.addUpdateRange(0, live);
    (this.mesh.geometry as THREE.InstancedBufferGeometry).instanceCount = live;
    this.mesh.visible = live > 0;
  }
  private ids = new Uint32Array(8192);
  private winds: THREE.Vector2[] = [];
  private counts = new Uint32Array(512);

  dispose() {
    this.data.dispose();
    this.sprites.dispose();
    this.mesh.geometry.dispose();
    (this.mesh.material as THREE.Material).dispose();
  }
}

/** Burning flecks: igniter spit and titanium sparks, falling and cooling. */
export class Sparks {
  readonly mesh: THREE.Points;
  private uniforms: Record<string, THREE.IUniform>;
  constructor(list: { p: THREE.Vector3; v: THREE.Vector3; t: number; life: number; size: number }[], fx: FxUniforms) {
    const g = new THREE.BufferGeometry();
    g.setAttribute("position", new THREE.Float32BufferAttribute(list.flatMap((s) => s.p.toArray()), 3));
    g.setAttribute("aV", new THREE.Float32BufferAttribute(list.flatMap((s) => s.v.toArray()), 3));
    g.setAttribute("aT", new THREE.Float32BufferAttribute(list.flatMap((s) => [s.t, s.life, s.size]), 3));
    this.uniforms = { ...fx, uT: { value: 0 }, uScale: { value: 1000 } };
    this.mesh = new THREE.Points(
      g,
      new THREE.ShaderMaterial({
        uniforms: this.uniforms, transparent: true, depthTest: false, depthWrite: false, toneMapped: false, blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneFactor,
        vertexShader: `attribute vec3 aV; attribute vec3 aT; uniform float uT; uniform float uScale; varying float vH; varying float vZ;
          void main(){ float a = uT-aT.x; vH = 0.0; gl_Position = vec4(2.0,2.0,2.0,1.0); gl_PointSize = 0.0; if (a < 0.0 || a > aT.y) return;
            float k = 0.22*(1.0-exp(-a/0.22)); vec3 p = position+aV*k+vec3(0.0,-4.9*a*a,0.0); p.y = max(p.y,0.01); vec4 v = viewMatrix*vec4(p,1.0); vZ = -v.z; gl_Position = projectionMatrix*v;
            float s = aT.z*uScale/max(vZ,0.05); float t = 1.0-a/aT.y; vH = t*t*min(1.0,s*s); gl_PointSize = max(1.5,s); }`,
        fragmentShader: `varying float vH; varying float vZ; uniform sampler2D uDepth; uniform vec2 uFxSize; uniform float uNear; uniform float uFar;
          void main(){ float d = texture2D(uDepth,gl_FragCoord.xy/uFxSize).r; float z = d >= 1.0 ? 1e9 : uNear*uFar/(uFar-d*(uFar-uNear)); if (z < vZ || vH <= 0.0) discard;
            float r = length(gl_PointCoord-0.5)*2.0; float k = exp(-r*r*4.0)*vH; gl_FragColor = vec4(mix(vec3(1.0,0.28,0.05),vec3(1.0,0.82,0.5),vH)*k*26.0,0.0); }`,
      }),
    );
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = 3;
  }
  update(t: number, cam: THREE.PerspectiveCamera, height: number) {
    this.uniforms.uT.value = t;
    this.uniforms.uScale.value = height / (2 * Math.tan(THREE.MathUtils.degToRad(cam.fov / 2)));
  }
  dispose() {
    this.mesh.geometry.dispose();
    (this.mesh.material as THREE.Material).dispose();
  }
}
