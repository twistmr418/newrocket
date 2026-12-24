import * as THREE from "three";
import { FullScreenQuad } from "three/examples/jsm/postprocessing/Pass.js";
import { FXAAShader } from "three/examples/jsm/shaders/FXAAShader.js";
import type { Gfx } from "./quality";

const VERT = `varying vec2 vUv; void main(){ vUv = uv; gl_Position = vec4(position.xy, 0.0, 1.0); }`;
const DEPTH = `
uniform sampler2D tDepth; uniform mat4 uInvProj;
vec3 viewAt(vec2 uv){ vec4 c = uInvProj*vec4(vec3(uv,texture2D(tDepth,uv).r)*2.0-1.0,1.0); return c.xyz/c.w; }`;

/** What effects (smoke, flame) need to hide behind solid things. */
export interface FxUniforms {
  [k: string]: THREE.IUniform;
  uDepth: THREE.IUniform<THREE.Texture | null>;
  uFxSize: THREE.IUniform<THREE.Vector2>;
  uNear: THREE.IUniform<number>;
  uFar: THREE.IUniform<number>;
}

export const fxUniforms = (): FxUniforms => ({ uDepth: { value: null }, uFxSize: { value: new THREE.Vector2(1, 1) }, uNear: { value: 0.01 }, uFar: { value: 1000 } });

/** Layer that marks the parts to outline. */
export const OUTLINE_LAYER = 6;

/**
 * From scene to screen: high-dynamic-range colour with multisampled edges,
 * ambient occlusion from the depth buffer, smoke and flame at their own
 * resolution, heat shimmer, bloom, then film-like tone mapping.
 *
 * Result maps (temperature, stress) are marked in the alpha channel and skip
 * exposure, tone mapping and bloom, so a colour on the part is exactly the
 * colour in the legend.
 */
export class Pipeline {
  readonly fx: FxUniforms;
  exposure = 1;
  bloom = 0.05;
  vignette = 0.16;
  /** How far the foot of the picture is darkened, for the words that stand there. */
  foot = 0;
  /** Studio light: plain, bright tones in place of the film look. */
  indoors = false;
  /** Size of the crevices that ambient occlusion darkens, m. */
  aoRadius = 0.09;
  outlineOn = false;
  /** Screen position and strength of extra glare, e.g. the flame close up. */
  private scene!: THREE.WebGLRenderTarget;
  private fxRt: THREE.WebGLRenderTarget;
  private hazeRt: THREE.WebGLRenderTarget;
  private maskRt: THREE.WebGLRenderTarget;
  /** Lines and labels, in exact display colours. */
  private overRt: THREE.WebGLRenderTarget;
  private aoA: THREE.WebGLRenderTarget;
  private aoB: THREE.WebGLRenderTarget;
  private ldr: THREE.WebGLRenderTarget;
  private mips: THREE.WebGLRenderTarget[] = [];
  private w = 1;
  private h = 1;
  private quad = new FullScreenQuad();
  private ao: THREE.ShaderMaterial;
  private aoBlur: THREE.ShaderMaterial;
  private down: THREE.ShaderMaterial;
  private up: THREE.ShaderMaterial;
  private final: THREE.ShaderMaterial;
  private fxaa: THREE.ShaderMaterial;
  private mask: THREE.ShaderMaterial;
  private frame = 0;

  constructor(private renderer: THREE.WebGLRenderer, private gfx: Gfx, fx: FxUniforms) {
    const half = { type: THREE.HalfFloatType, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false } as const;
    this.fxRt = new THREE.WebGLRenderTarget(4, 4, half);
    this.hazeRt = new THREE.WebGLRenderTarget(4, 4, half);
    this.maskRt = new THREE.WebGLRenderTarget(4, 4, { depthBuffer: false });
    this.overRt = new THREE.WebGLRenderTarget(4, 4, { ...half, samples: 4 });
    this.aoA = new THREE.WebGLRenderTarget(4, 4, { depthBuffer: false });
    this.aoB = new THREE.WebGLRenderTarget(4, 4, { depthBuffer: false });
    this.ldr = new THREE.WebGLRenderTarget(4, 4, { depthBuffer: false });
    for (let i = 0; i < 6; i++) this.mips.push(new THREE.WebGLRenderTarget(4, 4, half));
    this.fx = fx;
    const mat = (frag: string, uniforms: Record<string, THREE.IUniform>, defines = {}) =>
      new THREE.ShaderMaterial({ vertexShader: VERT, fragmentShader: frag, uniforms, defines, depthTest: false, depthWrite: false, toneMapped: false });

    // Horizon-based ambient occlusion (after Jimenez et al. 2016, "Practical
    // Real-Time Strategies for Accurate Indirect Occlusion").
    this.ao = mat(
      `varying vec2 vUv; ${DEPTH} uniform vec2 px; uniform float radius; uniform float scale; uniform float frame;
       // Always a texel's own middle: between two rows the depth of one with the place of the other tilts flat ground.
       vec3 seen(vec2 uv){ return viewAt((floor(uv/px)+0.5)*px); }
       void main(){
         vec2 at = (floor(vUv/px+0.1)+0.5)*px; float raw = texture2D(tDepth,at).r; if (raw >= 0.999999) { gl_FragColor = vec4(0.5,0.0,0.0,1.0); return; }
         vec3 P = seen(at); vec3 l = P-seen(at-vec2(px.x,0.0)), r = seen(at+vec2(px.x,0.0))-P, d = P-seen(at-vec2(0.0,px.y)), u = seen(at+vec2(0.0,px.y))-P;
         vec3 N = normalize(cross(abs(l.z) < abs(r.z) ? l : r, abs(d.z) < abs(u.z) ? d : u)); vec3 V = normalize(-P); if (dot(N,V) < 0.0) N = -N;
         float n1 = fract(52.9829189*fract(dot(floor(gl_FragCoord.xy),vec2(0.06711056,0.00583715)))); float n2 = fract(dot(floor(gl_FragCoord.xy),vec2(0.7548777,0.5698403)));
         float rp = clamp(radius*scale/max(-P.z,1e-4),0.0,0.22); if (rp < px.y) { gl_FragColor = vec4(0.5,0.0,0.0,1.0); return; }
         float vis = 0.0;
         for (int s = 0; s < SLICES; s++) { float ph = (float(s)+n1)*3.14159265/float(SLICES); vec2 om = vec2(cos(ph),sin(ph)); vec3 dv = vec3(om,0.0);
           vec3 od = dv-dot(dv,V)*V; vec3 ax = cross(dv,V); vec3 pn = N-ax*dot(N,ax)/max(dot(ax,ax),1e-6); float pl = length(pn); float cn = clamp(dot(pn,V)/max(pl,1e-5),-1.0,1.0); float n = sign(dot(od,pn))*acos(cn);
           for (int side = 0; side < 2; side++) { float sg = side == 0 ? -1.0 : 1.0; float hc = -1.0;
             for (int k = 0; k < STEPS; k++) { float t = (float(k)+n2)/float(STEPS); t = t*t+0.012; vec2 uv = at+sg*om*vec2(px.x/px.y,1.0)*max(t*rp,px.y*1.5); vec3 q = seen(uv)-P; float ql = length(q); float w = clamp(1.0-(ql-radius*0.5)/(radius*0.9),0.0,1.0); hc = max(hc,mix(-1.0,dot(q/max(ql,1e-6),V),w)); }
             float h = n+clamp(sg*acos(clamp(hc,-1.0,1.0))-n,-1.5707963,1.5707963); vis += pl*(cn+2.0*h*sin(n)-cos(2.0*h-n))*0.25; } }
         vis /= float(SLICES); gl_FragColor = vec4(mix(1.0,vis,smoothstep(px.y,px.y*5.0,rp))*0.5,0.0,0.0,1.0); }`,
      { tDepth: { value: null }, uInvProj: { value: new THREE.Matrix4() }, px: { value: new THREE.Vector2() }, radius: { value: 0.1 }, scale: { value: 1 }, frame: { value: 0 } },
      { SLICES: Math.max(1, gfx.aoSlices), STEPS: Math.max(1, gfx.aoSteps) },
    );
    this.aoBlur = mat(
      `varying vec2 vUv; ${DEPTH} uniform sampler2D t; uniform vec2 px;
       void main(){ float z = viewAt(vUv).z; float a = 0.0, w = 0.0; for (int j = -2; j < 3; j++) for (int i = -2; i < 3; i++) { vec2 u = vUv+vec2(i,j)*px; float k = exp(-abs(viewAt(u).z-z)*90.0/max(1.0,-z*0.5)); a += texture2D(t,u).r*k; w += k; } gl_FragColor = vec4(clamp(a/max(w,1e-4)*2.0,0.0,1.0),0.0,0.0,1.0); }`,
      { tDepth: { value: null }, uInvProj: { value: new THREE.Matrix4() }, t: { value: null }, px: { value: new THREE.Vector2() } },
    );
    this.down = mat(
      `varying vec2 vUv; uniform sampler2D t; uniform sampler2D f; uniform vec2 px; uniform float first; uniform float exposure;
       vec3 s(vec2 o){ vec4 c = texture2D(t,vUv+o*px); if (first > 0.5) { vec4 e = texture2D(f,vUv+o*px); c.rgb = (c.rgb*c.a*(1.0-e.a)+e.rgb)*exposure; float l = max(c.r,max(c.g,c.b)); c.rgb *= clamp((l-0.9)/0.9,0.0,1.0); c.rgb = min(c.rgb,vec3(60.0)); } return c.rgb; }
       vec3 k(vec3 a, vec3 b, vec3 c, vec3 d){ vec3 m = (a+b+c+d)*0.25; if (first > 0.5) m /= 1.0+max(m.r,max(m.g,m.b))*0.12; return m; }
       void main(){ vec3 a=s(vec2(-2,2)),b=s(vec2(0,2)),c=s(vec2(2,2)),d=s(vec2(-2,0)),e=s(vec2(0)),g=s(vec2(2,0)),h=s(vec2(-2,-2)),i=s(vec2(0,-2)),j=s(vec2(2,-2)),l=s(vec2(-1,1)),m=s(vec2(1,1)),n=s(vec2(-1,-1)),o=s(vec2(1,-1));
         gl_FragColor = vec4(k(l,m,n,o)*0.5+k(a,b,d,e)*0.125+k(b,c,e,g)*0.125+k(d,e,h,i)*0.125+k(e,g,i,j)*0.125,1.0); }`,
      { t: { value: null }, f: { value: null }, px: { value: new THREE.Vector2() }, first: { value: 0 }, exposure: { value: 1 } },
    );
    this.up = mat(
      `varying vec2 vUv; uniform sampler2D t; uniform vec2 px; uniform float k;
       void main(){ vec3 c = texture2D(t,vUv).rgb*4.0; c += (texture2D(t,vUv+vec2(px.x,0.0)).rgb+texture2D(t,vUv-vec2(px.x,0.0)).rgb+texture2D(t,vUv+vec2(0.0,px.y)).rgb+texture2D(t,vUv-vec2(0.0,px.y)).rgb)*2.0;
         c += texture2D(t,vUv+px).rgb+texture2D(t,vUv-px).rgb+texture2D(t,vUv+vec2(px.x,-px.y)).rgb+texture2D(t,vUv+vec2(-px.x,px.y)).rgb; gl_FragColor = vec4(c/16.0*k,1.0); }`,
      { t: { value: null }, px: { value: new THREE.Vector2() }, k: { value: 1 } },
    );
    this.up.blending = THREE.CustomBlending;
    this.up.blendSrc = THREE.OneFactor;
    this.up.blendDst = THREE.OneFactor;
    this.up.transparent = true;

    this.final = mat(
      `varying vec2 vUv; ${DEPTH}
       uniform sampler2D tScene; uniform sampler2D tFx; uniform sampler2D tHaze; uniform sampler2D tAo; uniform sampler2D tBloom; uniform sampler2D tMask; uniform sampler2D tOver; uniform float useOver;
       uniform vec2 px; uniform vec2 fxPx; uniform float exposure; uniform float bloom; uniform float vignette; uniform float foot; uniform float indoors; uniform float grain; uniform float seed; uniform float outline; uniform vec3 outlineColour; uniform float outlineWidth; uniform float useAo; uniform float useHaze; uniform float near; uniform float far;
       // AgX, as approximated by Benjamin Wrensch, with a little more contrast and colour.
       vec3 agx(vec3 v){
         v = mat3(0.842479062253094,0.0423282422610123,0.0423756549057051,0.0784335999999992,0.878468636469772,0.0784336,0.0792237451477643,0.0791661274605434,0.879142973793104)*max(v,0.0);
         v = clamp((log2(max(v,1e-10))+12.47393)/(4.026069+12.47393),0.0,1.0); vec3 x2 = v*v, x4 = x2*x2;
         v = 15.5*x4*x2-40.14*x4*v+31.96*x4-6.868*x2*v+0.4298*x2+0.1191*v-0.00232;
         v = pow(max(v,0.0),vec3(1.22)); float l = dot(v,vec3(0.2126,0.7152,0.0722)); v = l+1.32*(v-l);
         v = mat3(1.19687900512017,-0.0528968517574562,-0.0529716355144438,-0.0980208811401368,1.15190312990417,-0.0980434501171241,-0.0990297440797205,-0.0989611768448433,1.15107367264116)*v;
         v = clamp(v,0.0,1.0);
         // A gentle film curve, with warm highlights and cool shadows.
         v = mix(v,v*v*(3.0-2.0*v),0.55); l = dot(v,vec3(0.3,0.6,0.1)); v += vec3(0.012,0.004,-0.012)*smoothstep(0.3,0.9,l)+vec3(-0.006,0.0,0.010)*(1.0-smoothstep(0.0,0.45,l));
         return pow(clamp(v,0.0,1.0),vec3(2.2)); }
       // The studio's own curve (Khronos neutral): whites stay white and paint keeps its colour.
       vec3 neutral(vec3 c){ float x = min(c.r,min(c.g,c.b)); float o = x < 0.08 ? x-6.25*x*x : 0.04; c -= o; float p = max(c.r,max(c.g,c.b)); if (p < 0.76) return c;
         float d = 0.24, q = 1.0-d*d/(p+d-0.76); c *= q/p; float g = 1.0-1.0/(0.15*(p-q)+1.0); return mix(c,vec3(q),g); }
       float n21(vec2 p){ vec3 q = fract(vec3(p.xyx)*0.1031); q += dot(q,q.yzx+33.33); return fract((q.x+q.y)*q.z); }
       float farOff(vec2 u){ return near*far/(far-texture2D(tDepth,u).r*(far-near)); }
       // Smoke is drawn smaller than the picture. Mix only samples that lie as far off as this point does,
       // so it doesn't bleed over, or shrink back from, the edges of solid things.
       vec4 smoke(vec2 uv){
         vec4 c = texture2D(tFx,uv); if (fxPx.y < px.y*1.1) return c;
         vec2 k = fxPx*1.5; if (max(c.a,c.r)+texture2D(tFx,uv+k).a+texture2D(tFx,uv-k).a+texture2D(tFx,uv+vec2(k.x,-k.y)).a+texture2D(tFx,uv+vec2(-k.x,k.y)).a < 0.0005) return c;
         vec2 at = uv/fxPx-0.5, i = floor(at+0.5); float z = farOff(uv); vec4 s = vec4(0.0); float w = 0.0;
         for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { vec2 n = i+vec2(x,y), d = n-at; vec2 u = (n+0.5)*fxPx; float g = exp(-dot(d,d)*1.1)/(0.02+min(1.0,abs(farOff(u)-z)/z*12.0)); s += texture2D(tFx,u)*g; w += g; }
         return s/w; }
       void main(){
         vec2 uv = vUv; if (useHaze > 0.5) uv += texture2D(tHaze,vUv).rg;
         vec4 c = texture2D(tScene,uv); float graded = clamp(c.a,0.0,1.0);
         if (useAo > 0.5) { float a = texture2D(tAo,uv).r; vec3 al = clamp(c.rgb*0.5,0.0,0.8); c.rgb *= mix(vec3(1.0),max(vec3(a),((a*(al*2.0404-0.3324)+(-al*4.7951+0.6417))*a+(al*2.7552+0.6903))*a),mix(0.55,0.92,graded)); }
         vec4 e = smoke(uv);
         vec3 g = texture2D(tBloom,uv).rgb;
         vec2 q = (vUv-0.5)*vec2(px.y/px.x,1.0); float vig = 1.0-vignette*smoothstep(0.25,1.05,length(q)); vig *= 1.0-foot*smoothstep(0.6,0.05,vUv.y);
         vec3 lit = ((c.rgb*(1.0-e.a)+e.rgb)*exposure*vig)+g*bloom; lit = indoors > 0.5 ? clamp(neutral(lit),0.0,1.0) : agx(lit);
         vec3 raw = clamp(c.rgb,0.0,1.0)*(1.0-e.a)+agx(e.rgb*exposure+g*bloom*0.5)*step(0.0005,e.a+max(e.r,e.b));
         vec3 o = mix(raw,lit,graded);
         if (outline > 0.5) { vec2 m = texture2D(tMask,vUv).rg; vec2 mx = m, mn = m; vec2 k = px*outlineWidth;
           for (int i = 0; i < 12; i++) { float a = float(i)*0.5235988; vec2 s = texture2D(tMask,vUv+vec2(cos(a),sin(a))*k).rg; mx = max(mx,s); mn = min(mn,s); }
           float edge = clamp(mx.r-m.r,0.0,1.0); float seen = step(0.5,mx.g); o = mix(o,outlineColour,edge*mix(0.38,0.96,seen)); }
         if (useOver > 0.5) { vec4 ov = texture2D(tOver,vUv); o = o*(1.0-ov.a)+ov.rgb; }
         o += (n21(gl_FragCoord.xy+seed)-0.5)*(grain+1.0/255.0);
         o = mix(o*12.92,1.055*pow(max(o,0.0),vec3(1.0/2.4))-0.055,step(0.0031308,o));
         gl_FragColor = vec4(o,1.0); }`,
      {
        tDepth: { value: null }, uInvProj: { value: new THREE.Matrix4() }, tScene: { value: null }, tFx: { value: null }, tHaze: { value: null }, tAo: { value: null }, tBloom: { value: null }, tMask: { value: null }, tOver: { value: null }, useOver: { value: 0 },
        px: { value: new THREE.Vector2() }, fxPx: { value: new THREE.Vector2() }, exposure: { value: 1 }, bloom: { value: 0.05 }, vignette: { value: 0.16 }, foot: { value: 0 }, indoors: { value: 0 }, grain: { value: gfx.grain }, seed: { value: 0 },
        outline: { value: 0 }, outlineColour: { value: new THREE.Color("#f2551d") }, outlineWidth: { value: 1.6 }, useAo: { value: gfx.aoSlices ? 1 : 0 }, useHaze: { value: 0 }, near: { value: 0.1 }, far: { value: 1000 },
      },
    );
    this.fxaa = new THREE.ShaderMaterial({ ...FXAAShader, uniforms: THREE.UniformsUtils.clone(FXAAShader.uniforms), depthTest: false, depthWrite: false, toneMapped: false } as THREE.ShaderMaterialParameters);
    this.mask = new THREE.ShaderMaterial({
      uniforms: { ...this.fx },
      side: THREE.DoubleSide, depthTest: false, depthWrite: false, blending: THREE.CustomBlending, blendEquation: THREE.MaxEquation, blendSrc: THREE.OneFactor, blendDst: THREE.OneFactor,
      vertexShader: `varying float vZ; void main(){ vec4 p = modelViewMatrix*vec4(position,1.0); vZ = -p.z; gl_Position = projectionMatrix*p; }`,
      fragmentShader: `varying float vZ; uniform sampler2D uDepth; uniform vec2 uFxSize; uniform float uNear; uniform float uFar;
        void main(){ float d = texture2D(uDepth,gl_FragCoord.xy/uFxSize).r; float z = uNear*uFar/(uFar-d*(uFar-uNear)); gl_FragColor = vec4(1.0,vZ < z*1.004+0.002 ? 1.0 : 0.0,0.0,1.0); }`,
    });
  }

  resize(w: number, h: number) {
    this.w = Math.max(2, Math.round(w));
    this.h = Math.max(2, Math.round(h));
    this.scene?.depthTexture?.dispose();
    this.scene?.dispose();
    const depth = new THREE.DepthTexture(this.w, this.h, THREE.UnsignedIntType);
    this.scene = new THREE.WebGLRenderTarget(this.w, this.h, { type: THREE.HalfFloatType, samples: this.gfx.msaa, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthTexture: depth });
    const s = this.gfx.fxScale;
    this.fxRt.setSize(Math.ceil(this.w * s), Math.ceil(this.h * s));
    this.hazeRt.setSize(Math.ceil(this.w / 4), Math.ceil(this.h / 4));
    this.maskRt.setSize(this.w, this.h);
    this.overRt.setSize(this.w, this.h);
    this.ldr.setSize(this.w, this.h);
    const ah = this.gfx.tier === "cinematic" || this.gfx.tier === "ultra" ? 1 : 0.5;
    this.aoA.setSize(Math.ceil(this.w * ah), Math.ceil(this.h * ah));
    this.aoB.setSize(Math.ceil(this.w * ah), Math.ceil(this.h * ah));
    let [a, b] = [this.w, this.h];
    for (const m of this.mips) {
      a = Math.max(2, Math.ceil(a / 2));
      b = Math.max(2, Math.ceil(b / 2));
      m.setSize(a, b);
    }
  }

  private run(m: THREE.ShaderMaterial, target: THREE.WebGLRenderTarget | null) {
    this.quad.material = m;
    this.renderer.setRenderTarget(target);
    this.quad.render(this.renderer);
  }

  /** `fx`: smoke and flame; `haze`: screen shifts of hot air. */
  render(scene: THREE.Scene, camera: THREE.PerspectiveCamera, fx: THREE.Scene | null, haze: THREE.Scene | null, overlay: THREE.Scene | null = null, target: THREE.WebGLRenderTarget | null = null) {
    const r = this.renderer;
    const depth = this.scene.depthTexture;
    this.frame++;
    r.setRenderTarget(this.scene);
    r.clear();
    r.render(scene, camera);
    this.fx.uDepth.value = depth;
    this.fx.uNear.value = camera.near;
    this.fx.uFar.value = camera.far;
    const auto = r.autoClear;
    const shadows = r.shadowMap.autoUpdate;
    r.shadowMap.autoUpdate = false;
    const clearTo0 = (t: THREE.WebGLRenderTarget) => {
      r.setRenderTarget(t);
      r.setClearColor(0x000000, 0);
      r.clear();
    };
    r.autoClear = false;
    clearTo0(this.fxRt);
    if (fx) {
      this.fx.uFxSize.value.set(this.fxRt.width, this.fxRt.height);
      r.render(fx, camera);
    }
    if (haze) {
      clearTo0(this.hazeRt);
      this.fx.uFxSize.value.set(this.hazeRt.width, this.hazeRt.height);
      r.render(haze, camera);
    }
    if (overlay) {
      clearTo0(this.overRt);
      this.fx.uFxSize.value.set(this.overRt.width, this.overRt.height);
      r.render(overlay, camera);
    }
    if (this.outlineOn) {
      clearTo0(this.maskRt);
      this.fx.uFxSize.value.set(this.maskRt.width, this.maskRt.height);
      const layers = camera.layers.mask;
      const bg = scene.overrideMaterial;
      camera.layers.set(OUTLINE_LAYER);
      scene.overrideMaterial = this.mask;
      r.render(scene, camera);
      scene.overrideMaterial = bg;
      camera.layers.mask = layers;
    }
    r.shadowMap.autoUpdate = shadows;

    if (this.gfx.aoSlices) {
      const u = this.ao.uniforms;
      u.tDepth.value = depth;
      u.uInvProj.value.copy(camera.projectionMatrixInverse);
      u.px.value.set(1 / this.w, 1 / this.h);
      u.radius.value = this.aoRadius;
      u.scale.value = camera.projectionMatrix.elements[5] * 0.5;
      this.run(this.ao, this.aoA);
      const b = this.aoBlur.uniforms;
      b.tDepth.value = depth;
      b.uInvProj.value.copy(camera.projectionMatrixInverse);
      b.t.value = this.aoA.texture;
      b.px.value.set(1 / this.aoA.width, 1 / this.aoA.height);
      this.run(this.aoBlur, this.aoB);
    }

    if (this.gfx.bloom) {
      const d = this.down.uniforms;
      d.exposure.value = this.exposure;
      let src: THREE.WebGLRenderTarget = this.scene;
      this.mips.forEach((m, i) => {
        d.t.value = src.texture;
        d.f.value = this.fxRt.texture;
        d.first.value = i === 0 ? 1 : 0;
        d.px.value.set(1 / src.width, 1 / src.height);
        this.run(this.down, m);
        src = m;
      });
      const u = this.up.uniforms;
      for (let i = this.mips.length - 1; i > 0; i--) {
        u.t.value = this.mips[i].texture;
        u.px.value.set(1 / this.mips[i].width, 1 / this.mips[i].height);
        u.k.value = 0.85;
        this.run(this.up, this.mips[i - 1]);
      }
    }

    const f = this.final.uniforms;
    f.tScene.value = this.scene.texture;
    f.tFx.value = this.fxRt.texture;
    f.tHaze.value = this.hazeRt.texture;
    f.useHaze.value = haze ? 1 : 0;
    f.tAo.value = this.aoB.texture;
    f.tBloom.value = this.mips[0].texture;
    f.tMask.value = this.maskRt.texture;
    f.tOver.value = this.overRt.texture;
    f.useOver.value = overlay ? 1 : 0;
    f.outline.value = this.outlineOn ? 1 : 0;
    f.outlineWidth.value = 1.5 * Math.max(1, this.h / Math.max(1, r.domElement.clientHeight || this.h));
    f.px.value.set(1 / this.w, 1 / this.h);
    f.fxPx.value.set(1 / this.fxRt.width, 1 / this.fxRt.height);
    f.near.value = camera.near;
    f.far.value = camera.far;
    f.exposure.value = this.exposure;
    f.bloom.value = this.gfx.bloom ? this.bloom : 0;
    f.vignette.value = this.vignette;
    f.foot.value = this.foot;
    f.indoors.value = this.indoors ? 1 : 0;
    f.seed.value = this.gfx.grain ? this.frame % 97 : 0;
    if (this.gfx.fxaa) {
      this.run(this.final, this.ldr);
      this.fxaa.uniforms.tDiffuse.value = this.ldr.texture;
      this.fxaa.uniforms.resolution.value.set(1 / this.w, 1 / this.h);
      this.run(this.fxaa, target);
    } else {
      this.run(this.final, target);
    }
    r.setRenderTarget(null);
    r.autoClear = auto;
  }

  dispose() {
    for (const t of [this.scene, this.fxRt, this.hazeRt, this.maskRt, this.overRt, this.aoA, this.aoB, this.ldr, ...this.mips]) t?.dispose();
    for (const m of [this.ao, this.aoBlur, this.down, this.up, this.final, this.fxaa, this.mask]) m.dispose();
    this.quad.dispose();
  }
}
