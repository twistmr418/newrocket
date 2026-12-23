import * as THREE from "three";
import { FullScreenQuad } from "three/examples/jsm/postprocessing/Pass.js";
import { NOISE } from "./glsl";

// Surface textures drawn by the graphics card at start-up: tiling detail
// maps (bumps, colour variation, roughness) for the ground and for each kind
// of rocket material, and the lit smoke puffs. Nothing is loaded from disk.

const VERT = /* glsl */ `varying vec2 vUv; void main(){ vUv = uv; gl_Position = vec4(position.xy, 0.0, 1.0); }`;

export function pass(renderer: THREE.WebGLRenderer, target: THREE.WebGLRenderTarget | null, frag: string, uniforms: Record<string, THREE.IUniform> = {}, layer = 0) {
  const m = new THREE.ShaderMaterial({ vertexShader: VERT, fragmentShader: frag, uniforms, depthTest: false, depthWrite: false, toneMapped: false });
  const q = new FullScreenQuad(m);
  const was = renderer.getRenderTarget();
  renderer.setRenderTarget(target, layer);
  q.render(renderer);
  renderer.setRenderTarget(was);
  m.dispose();
  q.dispose();
}

export type Detail = "playa" | "wound" | "weave" | "twill" | "kraft" | "ply" | "metal" | "printed" | "paint" | "nylon" | "cord";

/** Each surface: `vec4 surface(vec2 uv)` gives height, colour (1 = as is), roughness offset (0.5 = as is) and unused. */
const SURFACES: Record<Detail, { code: string; relief: number }> = {
  // Dried lake bed: plates a hand wide, their edges curled up, hairline
  // cracks between, and older, larger cracks across several plates.
  playa: {
    relief: 11,
    code: `vec4 surface(vec2 uv){
      vec2 w = vec2(fbmP(uv*10.0,vec2(10.0),4), fbmP(uv*10.0+5.0,vec2(10.0),4))-0.5;
      vec3 c = cellsP(uv*34.0+w*0.8, vec2(34.0));
      vec3 b = cellsP(uv*9.0+w*0.42, vec2(9.0));
      float open = smoothstep(0.35,0.75,fbmP(uv*5.0,vec2(5.0),4));
      float crack = (1.0-smoothstep(0.0,0.045,c.x))*(0.25+0.75*open);
      float big = 1.0-smoothstep(0.0,0.03,b.x);
      float curl = exp(-c.x*9.0)*0.35;
      float grit = fbmP(uv*180.0,vec2(180.0),3), fine = fbmP(uv*46.0,vec2(46.0),4), soft = fbmP(uv*7.0,vec2(7.0),5);
      float h = 0.6+curl*0.22+(fine-0.5)*0.13+(grit-0.5)*0.13+(c.z-0.5)*0.05-crack*0.5-big*0.42;
      float a = 1.0+(c.z-0.5)*0.10+(soft-0.5)*0.24+(grit-0.5)*0.22+(fine-0.5)*0.12;
      float core = (1.0-smoothstep(0.0,0.024,c.x))*(0.3+0.7*open), deep = 1.0-smoothstep(0.0,0.017,b.x);
      a *= (1.0-core*0.5)*(1.0-deep*0.62);
      return vec4(h, a*0.5, 0.5+(grit-0.5)*0.2, 1.0); }`,
  },
  // Filament-wound glass tube: glossy resin over crossing bands of fibre.
  wound: {
    relief: 2.2,
    code: `vec4 surface(vec2 uv){
      float a = fract((uv.x*4.0+uv.y*3.0)), b = fract((uv.x*4.0-uv.y*3.0));
      float ta = abs(a-0.5)*2.0, tb = abs(b-0.5)*2.0;
      float over = step(0.5, fract(floor(uv.x*4.0+uv.y*3.0)*0.5+floor(uv.x*4.0-uv.y*3.0)*0.5));
      float fa = vnoiseP(vec2((uv.x*4.0+uv.y*3.0)*40.0,(uv.x*4.0-uv.y*3.0)*2.0),vec2(160.0,8.0));
      float fb = vnoiseP(vec2((uv.x*4.0-uv.y*3.0)*40.0,(uv.x*4.0+uv.y*3.0)*2.0),vec2(160.0,8.0));
      float edge = mix(ta,tb,over); float fibre = mix(fa,fb,over);
      float n = fbmP(uv*6.0,vec2(6.0),5);
      float col = 1.0+(over-0.5)*0.05+(fibre-0.5)*0.10-smoothstep(0.86,1.0,edge)*0.07+(n-0.5)*0.05;
      return vec4(0.5+(1.0-edge*edge)*0.25+(fibre-0.5)*0.12, col*0.5, 0.5+(n-0.5)*0.16, 1.0); }`,
  },
  // Woven glass laminate (G10/FR4 sheet).
  weave: {
    relief: 1.6,
    code: `vec4 surface(vec2 uv){
      vec2 p = uv*48.0; vec2 f = fract(p)-0.5; float o = mod(floor(p.x)+floor(p.y),2.0);
      float u = o > 0.5 ? cos(f.x*3.1416)*0.8+0.2*cos(f.y*6.283) : cos(f.y*3.1416)*0.8+0.2*cos(f.x*6.283);
      float fib = o > 0.5 ? vnoiseP(vec2(p.x*1.0,p.y*14.0),vec2(48.0,672.0)) : vnoiseP(vec2(p.x*14.0,p.y*1.0),vec2(672.0,48.0));
      float n = fbmP(uv*7.0,vec2(7.0),5);
      return vec4(0.5+u*0.22+(fib-0.5)*0.12, (1.0+(o-0.5)*0.045+(fib-0.5)*0.07+(n-0.5)*0.05)*0.5, 0.5+(n-0.5)*0.16, 1.0); }`,
  },
  // Carbon fibre, 2x2 twill.
  twill: {
    relief: 3.4,
    code: `vec4 surface(vec2 uv){
      vec2 p = uv*32.0; vec2 c = floor(p), f = fract(p)-0.5; float o = step(1.5, mod(c.x+c.y,4.0));
      float fib = o > 0.5 ? vnoiseP(vec2(p.x,p.y*18.0),vec2(32.0,576.0)) : vnoiseP(vec2(p.x*18.0,p.y),vec2(576.0,32.0));
      float along = o > 0.5 ? f.y : f.x; float h = sqrt(max(0.0,1.0-along*along*3.4));
      return vec4(0.35+h*0.4+(fib-0.5)*0.18, (0.62+o*0.62+(fib-0.5)*0.5)*0.5, 0.5+(o-0.5)*0.12, 1.0); }`,
  },
  // Kraft paper tube: fibres, and the spiral seam where the strip was wound.
  kraft: {
    relief: 5,
    code: `vec4 surface(vec2 uv){
      float s = fract(uv.y*2.0+uv.x); float seam = smoothstep(0.0,0.012,s)*smoothstep(1.0,0.975,s);
      float a = fbmP(vec2(uv.x*24.0,uv.y*120.0),vec2(24.0,120.0),4), b = fbmP(vec2(uv.x*110.0,uv.y*20.0),vec2(110.0,20.0),4), g = fbmP(uv*200.0,vec2(200.0),2);
      float fib = (a+b)*0.5;
      return vec4(0.4+seam*0.35+(fib-0.5)*0.4+(g-0.5)*0.2, (1.0+(fib-0.5)*0.42+(g-0.5)*0.16-(1.0-seam)*0.22)*0.5, 0.55+(g-0.5)*0.2, 1.0); }`,
  },
  // Birch or balsa sheet: long grain, with pores.
  ply: {
    relief: 4,
    code: `vec4 surface(vec2 uv){
      float w = fbmP(uv*vec2(4.0,2.0),vec2(4.0,2.0),4);
      float g = fbmP(vec2(uv.x*60.0+w*6.0,uv.y*3.0),vec2(60.0,3.0),4), f = fbmP(vec2(uv.x*320.0,uv.y*16.0),vec2(320.0,16.0),2);
      float ring = 0.5+0.5*sin((uv.x*9.0+w*3.0)*6.2832);
      float pore = smoothstep(0.76,0.86,vnoiseP(vec2(uv.x*240.0,uv.y*22.0),vec2(240.0,22.0)));
      return vec4(0.5+(g-0.5)*0.35+(f-0.5)*0.2-pore*0.35, (0.98+(g-0.5)*0.5+(ring-0.5)*0.12+(f-0.5)*0.2-pore*0.22)*0.5, 0.52+(f-0.5)*0.2, 1.0); }`,
  },
  // Turned or drawn metal: fine lines round the axis and a few scuffs.
  metal: {
    relief: 1.4,
    code: `vec4 surface(vec2 uv){
      float l = fbmP(vec2(uv.x*3.0,uv.y*420.0),vec2(3.0,420.0),3), n = fbmP(uv*5.0,vec2(5.0),5);
      float sc = smoothstep(0.80,0.90,vnoiseP(vec2(uv.x*20.0+uv.y*60.0,uv.y*8.0),vec2(20.0,8.0)));
      return vec4(0.5+(l-0.5)*0.7-sc*0.05, (1.0+(l-0.5)*0.10+(n-0.5)*0.08)*0.5, 0.5+(l-0.5)*0.35+(n-0.5)*0.35+sc*0.08, 1.0); }`,
  },
  // 3D print: layer lines every 0.2 mm on a 25 mm tile.
  printed: {
    relief: 5,
    code: `vec4 surface(vec2 uv){
      float y = uv.y*125.0+(vnoiseP(uv*vec2(12.0,40.0),vec2(12.0,40.0))-0.5)*0.12; float f = fract(y)-0.5;
      float k = h11(mod(floor(y),125.0)); float n = fbmP(uv*20.0,vec2(20.0),4);
      return vec4(0.5+sqrt(max(0.0,1.0-f*f*3.6))*0.35+(k-0.5)*0.12, (1.0+(k-0.5)*0.05-smoothstep(0.32,0.5,abs(f))*0.16+(n-0.5)*0.05)*0.5, 0.5+(n-0.5)*0.12, 1.0); }`,
  },
  // Sprayed paint or gel coat: orange peel, dust nibs and faint wipe marks.
  paint: {
    relief: 0.85,
    code: `vec4 surface(vec2 uv){
      float p = fbmP(uv*70.0,vec2(70.0),2), s = fbmP(uv*4.0,vec2(4.0),6), w = fbmP(vec2(uv.x*7.0+uv.y*3.0,uv.y*70.0),vec2(7.0,70.0),3);
      float nib = smoothstep(0.93,0.985,vnoiseP(uv*90.0,vec2(90.0)));
      return vec4(0.5+(p-0.5)*0.7+nib*0.25, (1.0+(s-0.5)*0.045)*0.5, 0.5+(s-0.5)*0.42+(w-0.5)*0.14, 1.0); }`,
  },
  // Ripstop nylon: plain weave with a heavier thread every few millimetres.
  nylon: {
    relief: 3,
    code: `vec4 surface(vec2 uv){
      vec2 p = uv*96.0; vec2 f = fract(p)-0.5; float o = mod(floor(p.x)+floor(p.y),2.0);
      float u = o > 0.5 ? cos(f.x*3.1416) : cos(f.y*3.1416);
      vec2 g = abs(fract(uv*8.0)-0.5); float rib = smoothstep(0.455,0.48,max(g.x,g.y));
      float n = fbmP(uv*5.0,vec2(5.0),5);
      return vec4(0.35+u*0.18+rib*0.4, (1.0+(o-0.5)*0.05+rib*0.10+(n-0.5)*0.08)*0.5, 0.5, 1.0); }`,
  },
  // Braided cord.
  cord: {
    relief: 7,
    code: `vec4 surface(vec2 uv){
      vec2 p = vec2(uv.x*4.0+uv.y*24.0,uv.x*4.0-uv.y*24.0); vec2 f = fract(p)-0.5; float o = mod(floor(p.x)+floor(p.y),2.0);
      float u = 1.0-2.0*abs(o > 0.5 ? f.x : f.y); float fib = vnoiseP(p*vec2(6.0,6.0),vec2(24.0));
      return vec4(0.2+u*0.6, (0.72+u*0.34+(fib-0.5)*0.2)*0.5, 0.5, 1.0); }`,
  },
};

/** Bakes and keeps the detail maps: red and green the surface normal, blue the colour, alpha the roughness. */
export class DetailMaps {
  private made = new Map<Detail, THREE.WebGLRenderTarget>();
  constructor(private renderer: THREE.WebGLRenderer, private size: number) {}

  get(kind: Detail): THREE.Texture {
    const have = this.made.get(kind);
    if (have) return have.texture;
    const size = kind === "playa" ? Math.max(1024, Math.min(4096, this.size * 2)) : Math.min(1024, this.size);
    const s = SURFACES[kind];
    const rough = new THREE.WebGLRenderTarget(size, size, {
      type: THREE.HalfFloatType, minFilter: THREE.NearestFilter, magFilter: THREE.NearestFilter,
      wrapS: THREE.RepeatWrapping, wrapT: THREE.RepeatWrapping, depthBuffer: false,
    });
    pass(this.renderer, rough, `varying vec2 vUv;\n${NOISE}\n${s.code}\nvoid main(){ gl_FragColor = surface(vUv); }`);
    const out = new THREE.WebGLRenderTarget(size, size, {
      minFilter: THREE.LinearMipmapLinearFilter, magFilter: THREE.LinearFilter, generateMipmaps: true,
      wrapS: THREE.RepeatWrapping, wrapT: THREE.RepeatWrapping, depthBuffer: false, anisotropy: Math.min(8, this.renderer.capabilities.getMaxAnisotropy()),
    });
    // Slopes from the height, and a little shade in the hollows.
    pass(
      this.renderer, out,
      `varying vec2 vUv; uniform sampler2D t; uniform float px; uniform float k;
       void main(){ vec2 e = vec2(px,0.0); vec4 c = texture2D(t,vUv);
         float l = texture2D(t,fract(vUv-e.xy)).r, r = texture2D(t,fract(vUv+e.xy)).r, d = texture2D(t,fract(vUv-e.yx)).r, u = texture2D(t,fract(vUv+e.yx)).r;
         vec3 n = normalize(vec3((l-r)*k,(d-u)*k,1.0)); float hollow = clamp((l+r+d+u)*0.25-c.r,0.0,1.0);
         gl_FragColor = vec4(n.xy*0.5+0.5, clamp(c.g*(1.0-hollow*1.5),0.0,1.0), clamp(c.b,0.0,1.0)); }`,
      { t: { value: rough.texture }, px: { value: 1 / size }, k: { value: s.relief * (size / 1024) } },
    );
    rough.dispose();
    this.made.set(kind, out);
    return out.texture;
  }

  dispose() {
    for (const t of this.made.values()) t.dispose();
    this.made.clear();
  }
}

/**
 * Smoke puffs lit from six sides: each cell of the atlas is a different
 * cloud of smoke, ray-marched once with the light coming from the right,
 * top, front (rgb of `pos`) and left, bottom, back (rgb of `neg`); alpha is
 * how much of the background it hides. Mixed at run time for any sun
 * direction, a flat sprite then shades like a real volume.
 */
export function bakePuffs(renderer: THREE.WebGLRenderer, cell: number, grid = 4): { pos: THREE.Texture; neg: THREE.Texture; dispose(): void } {
  const make = (neg: boolean) => {
    const rt = new THREE.WebGLRenderTarget(cell * grid, cell * grid, {
      minFilter: THREE.LinearMipmapLinearFilter, magFilter: THREE.LinearFilter, generateMipmaps: true, depthBuffer: false,
    });
    pass(
      renderer, rt,
      `varying vec2 vUv; ${NOISE}
       uniform float grid; uniform float neg;
       float dens(vec3 p, float s){
         float r = length(p); if (r > 1.0) return 0.0;
         vec3 q = p*2.1+vec3(s*13.7,s*7.1,s*3.3);
         vec3 w = vec3(fbm3(q,3),fbm3(q+5.2,3),fbm3(q+9.7,3))-0.5;
         float n = fbm3(q*1.35+w*1.9,5);
         float b = 1.0-abs(fbm3(q*2.6+w*2.4,4)*2.0-1.0);
         return clamp((n*0.75+b*0.38-0.30-r*r*0.62)*4.2,0.0,1.0)*(1.0-smoothstep(0.72,1.0,r)); }
       float lit(vec3 p, vec3 l, float s){ float t = 0.0; for (int i = 1; i <= 6; i++) { float k = float(i)*0.10; t += dens(p+l*k,s)*0.10; } return exp(-t*4.6); }
       void main(){
         vec2 g = vUv*grid; float s = floor(g.x)+floor(g.y)*grid+1.0; vec2 q = (fract(g)*2.0-1.0)*1.04;
         vec3 acc = vec3(0.0); float T = 1.0; const float dz = 0.05;
         vec3 a = neg > 0.5 ? vec3(-1.0) : vec3(1.0);
         for (int i = 0; i < 40; i++) { vec3 p = vec3(q,0.975-float(i)*dz); float d = dens(p,s); if (d < 0.004) continue;
           float o = 1.0-exp(-d*dz*8.0);
           vec3 L = vec3(lit(p,vec3(a.x,0,0),s),lit(p,vec3(0,a.y,0),s),lit(p,vec3(0,0,a.z),s));
           acc += T*o*L; T *= 1.0-o; if (T < 0.01) break; }
         float al = 1.0-T; gl_FragColor = vec4(al > 0.002 ? acc/al : vec3(0.5), al*(1.0-smoothstep(0.88,0.99,max(abs(q.x),abs(q.y))))); }`,
      { grid: { value: grid }, neg: { value: neg ? 1 : 0 } },
    );
    return rt;
  };
  const a = make(false);
  const b = make(true);
  return { pos: a.texture, neg: b.texture, dispose: () => (a.dispose(), b.dispose()) };
}

/** How long the graphics card takes over a fixed piece of work, in milliseconds. */
export function timeGpu(renderer: THREE.WebGLRenderer): number {
  const rt = new THREE.WebGLRenderTarget(768, 768, { depthBuffer: false });
  const m = new THREE.ShaderMaterial({
    vertexShader: VERT, depthTest: false, depthWrite: false, toneMapped: false, uniforms: { k: { value: 0 } },
    fragmentShader: /* glsl */ `varying vec2 vUv; uniform float k;
      void main(){ vec2 z = vUv; for (int i = 0; i < 640; i++) z = fract(vec2(z.x*z.x - z.y*z.y, 2.0*z.x*z.y) + vUv + k); gl_FragColor = vec4(z, 0.0, 1.0); }`,
  });
  const q = new FullScreenQuad(m);
  const px = new Uint8Array(4);
  const was = renderer.getRenderTarget();
  let best = Infinity;
  // The first round compiles the shader; reading a pixel waits for the drawing.
  for (let i = 0; i < 3; i++) {
    m.uniforms.k.value = i * 0.1;
    renderer.setRenderTarget(rt);
    const t = performance.now();
    q.render(renderer);
    renderer.readRenderTargetPixels(rt, 0, 0, 1, 1, px);
    if (i) best = Math.min(best, performance.now() - t);
  }
  renderer.setRenderTarget(was);
  for (const d of [rt, m, q]) d.dispose();
  return best;
}
