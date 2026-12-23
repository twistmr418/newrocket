import * as THREE from "three";
import { FullScreenQuad } from "three/examples/jsm/postprocessing/Pass.js";
import { AERIAL, NOISE, SKY_LOOKUP } from "./glsl";
import type { Gfx } from "./quality";
import type { AirUniforms } from "./sky";
import { COVER } from "./terrain";

/** Fair-weather cumulus, well above a hobby flight: base and top, m above the pad. */
export const CLOUD_BASE = 2900;
export const CLOUD_TOP = 4700;

const VERT = `varying vec2 vUv; void main(){ vUv = uv; gl_Position = vec4(position.xy, 1.0, 1.0); }`;

/** Clouds with real depth: marched through at low resolution and refined over a few frames. */
export class Clouds {
  readonly mesh: THREE.Mesh;
  private noise: THREE.WebGL3DRenderTarget;
  private a: THREE.WebGLRenderTarget;
  private b: THREE.WebGLRenderTarget;
  private march: THREE.ShaderMaterial;
  private quad: FullScreenQuad;
  private prev = new THREE.Matrix4();
  private lastPos = new THREE.Vector3(1e9, 0, 0);
  private frame = 0;
  private since = 0;
  /** Frames left until the picture has settled. */
  settling = 0;

  constructor(private renderer: THREE.WebGLRenderer, private air: AirUniforms, cover: THREE.IUniform, drift: THREE.IUniform, private gfx: Gfx) {
    const N = 64;
    this.noise = new THREE.WebGL3DRenderTarget(N, N, N, { minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false });
    const nt = this.noise.texture;
    nt.wrapS = nt.wrapT = nt.wrapR = THREE.RepeatWrapping;
    const bake = new THREE.ShaderMaterial({
      depthTest: false, depthWrite: false, toneMapped: false,
      uniforms: { z: { value: 0 } },
      vertexShader: VERT,
      fragmentShader: `varying vec2 vUv; uniform float z; ${NOISE}
        float wor(vec3 x, float p){ vec3 i = floor(x), f = fract(x); float d = 1.0; for (int a=-1;a<=1;a++) for (int b=-1;b<=1;b++) for (int c=-1;c<=1;c++) { vec3 g = vec3(a,b,c); vec3 r = g+h33(mod(i+g,p))-f; d = min(d,dot(r,r)); } return 1.0-sqrt(d); }
        float vp(vec3 x, float p){ vec3 i = floor(x), f = fract(x); f = f*f*(3.0-2.0*f);
          #define H(o) h31(mod(i+o,p))
          return mix(mix(mix(H(vec3(0,0,0)),H(vec3(1,0,0)),f.x),mix(H(vec3(0,1,0)),H(vec3(1,1,0)),f.x),f.y),mix(mix(H(vec3(0,0,1)),H(vec3(1,0,1)),f.x),mix(H(vec3(0,1,1)),H(vec3(1,1,1)),f.x),f.y),f.z); }
        void main(){ vec3 p = vec3(vUv,z); float v = vp(p*4.0,4.0)*0.5+vp(p*8.0,8.0)*0.3+vp(p*16.0,16.0)*0.2;
          float w = wor(p*4.0,4.0)*0.6+wor(p*8.0,8.0)*0.28+wor(p*16.0,16.0)*0.12; float hi = wor(p*8.0,8.0)*0.55+wor(p*16.0,16.0)*0.30+wor(p*24.0,24.0)*0.15;
          gl_FragColor = vec4(clamp(w*0.72+v*0.42-0.1,0.0,1.0),hi,v,1.0); }`,
    });
    const q = new FullScreenQuad(bake);
    const was = renderer.getRenderTarget();
    for (let i = 0; i < N; i++) {
      bake.uniforms.z.value = (i + 0.5) / N;
      renderer.setRenderTarget(this.noise, i);
      q.render(renderer);
    }
    renderer.setRenderTarget(was);
    bake.dispose();
    q.dispose();

    const rt = () => new THREE.WebGLRenderTarget(4, 4, { type: THREE.HalfFloatType, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false });
    this.a = rt();
    this.b = rt();
    this.march = new THREE.ShaderMaterial({
      depthTest: false, depthWrite: false, toneMapped: false,
      defines: { STEPS: gfx.cloudSteps },
      uniforms: {
        ...air, uNoise: { value: nt }, uCover: cover, uDrift: drift, uInvProj: { value: new THREE.Matrix4() }, uInvView: { value: new THREE.Matrix4() },
        uPrev: { value: this.prev }, uHist: { value: null }, uFrame: { value: 0 }, uKeep: { value: 0 }, uCam: { value: new THREE.Vector3() }, uAmb: { value: 1 },
      },
      vertexShader: VERT,
      fragmentShader: `
        precision highp sampler3D;
        varying vec2 vUv; uniform sampler3D uNoise; uniform vec2 uDrift; uniform mat4 uInvProj; uniform mat4 uInvView; uniform mat4 uPrev; uniform sampler2D uHist; uniform float uFrame; uniform float uKeep; uniform vec3 uCam; uniform float uAmb; uniform float uTime;
        ${NOISE} ${SKY_LOOKUP} ${AERIAL} ${COVER}
        const float B = ${CLOUD_BASE.toFixed(1)}; const float TT = ${CLOUD_TOP.toFixed(1)};
        float density(vec3 p, bool full){
          float h = (p.y-B)/(TT-B); if (h < 0.0 || h > 1.0) return 0.0;
          float c = cloudCover(p.xz,uDrift); if (c < 0.01) return 0.0;
          // Flat bases, domed tops that are taller where the cover is thick.
          float top = mix(0.28,1.0,c); float prof = smoothstep(0.0,0.09,h)*smoothstep(top,top*0.45,h);
          vec3 q = (p+vec3(uDrift.x,0.0,uDrift.y)*1.0)*0.00042; float n = texture(uNoise,q).r;
          float d = n-(1.0-c*prof)*0.94; if (d <= 0.0) return 0.0;
          if (full) { float e = texture(uNoise,q*5.3+vec3(0.0,uTime*0.0016,0.0)).g; d -= e*0.20*(1.0-smoothstep(0.0,0.35,d)); }
          return clamp(d*3.2,0.0,1.0); }
        float hg(float c, float g){ return (1.0-g*g)/(12.566*pow(1.0+g*g-2.0*g*c,1.5)); }
        void main(){
          vec4 vp = uInvProj*vec4(vUv*2.0-1.0,1.0,1.0); vec3 d = normalize((uInvView*vec4(vp.xyz/vp.w,0.0)).xyz);
          vec4 outc = vec4(0.0,0.0,0.0,1.0); vec3 o = uCam;
          float t0, t1;
          if (abs(d.y) < 0.004) d.y = d.y < 0.0 ? -0.004 : 0.004;
          float ta = (B-o.y)/d.y, tb = (TT-o.y)/d.y; t0 = max(0.0,min(ta,tb)); t1 = max(ta,tb);
          float LIM = 52000.0;
          if (t1 > 0.0 && t0 < LIM) {
            t1 = min(t1,min(LIM,t0+15000.0)); float ds = (t1-t0)/float(STEPS);
            float j = fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(0.06711056,0.00583715)))+uFrame*0.618034);
            float ca = dot(d,uSunDir); float ph = mix(hg(ca,0.72),hg(ca,-0.18),0.45)+0.035;
            vec3 sky = skyView(vec3(0.0,1.0,0.0))*0.9+skyView(normalize(vec3(-uSunDir.x,0.25,-uSunDir.z)))*0.6; vec3 gnd = uSunColour*max(uSunDir.y,0.0)*0.06;
            vec3 L = vec3(0.0); float T = 1.0, tm = 0.0, wm = 0.0;
            // Long strides through clear air; on meeting cloud, step back and go finely.
            float t = t0+j*ds; float st = ds; int clear = 0;
            for (int i = 0; i < STEPS*2; i++) { if (t > t1) break; vec3 p = o+d*t; bool fine = st < ds*0.9; float k = density(p,fine);
              if (k < 0.002) { if (fine && ++clear > 5) { st = ds; clear = 0; } t += st; continue; }
              if (!fine) { t = max(t0,t-ds)+ds*0.2*j; st = ds*0.2; clear = 0; continue; }
              clear = 0;
              float od = 0.0; for (int s = 0; s < 5; s++) { float l = 40.0*pow(1.9,float(s)); od += density(p+uSunDir*l,s < 2)*l*0.9; }
              float sg = 0.021; float bt = exp(-od*sg)*0.75+exp(-od*sg*0.22)*0.25; float powder = 1.0-exp(-k*9.0);
              float h = (p.y-B)/(TT-B); vec3 S = uSunColour*bt*ph*4.6*mix(powder,1.0,0.45)+(sky*(0.35+0.65*h)+gnd*(1.0-h))*0.62*uAmb+vec3(0.0015,0.002,0.0035);
              float a = 1.0-exp(-k*sg*st); L += T*a*S; tm += T*a*t; wm += T*a; T *= 1.0-a; if (T < 0.015) { T = 0.0; break; } t += st; }
            if (wm > 0.0) { float tt = tm/wm; float al = 1.0-T; vec3 c = aerial(L/al,o+d*tt,o); float far = smoothstep(LIM,LIM*0.45,tt); L = c*al*far; T = 1.0-al*far; }
            outc = vec4(L,T);
          }
          // Blend with where this patch of cloud was last frame.
          vec4 pc = uPrev*vec4(o+d*9000.0,1.0); vec2 pu = pc.xy/pc.w*0.5+0.5;
          if (uKeep > 0.0 && pc.w > 0.0 && all(greaterThan(pu,vec2(0.0))) && all(lessThan(pu,vec2(1.0)))) outc = mix(outc,texture2D(uHist,pu),uKeep);
          gl_FragColor = outc;
        }`,
    });
    this.quad = new FullScreenQuad(this.march);

    this.mesh = new THREE.Mesh(
      new THREE.PlaneGeometry(2, 2),
      new THREE.ShaderMaterial({
        depthWrite: false, toneMapped: false,
        blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.SrcAlphaFactor, blendSrcAlpha: THREE.ZeroFactor, blendDstAlpha: THREE.OneFactor,
        uniforms: { t: { value: null }, uSpread: { value: 1 } },
        vertexShader: `varying vec2 vUv; void main(){ vUv = uv; gl_Position = vec4(position.xy, 0.9999999, 1.0); }`,
// Nine samples, wide while the picture is still grainy and tight once it has settled.
        fragmentShader: `varying vec2 vUv; uniform sampler2D t; uniform float uSpread;
          void main(){ vec2 e = uSpread/vec2(textureSize(t,0)); vec4 c = texture2D(t,vUv)*0.25;
            c += (texture2D(t,vUv+vec2(e.x,0.0))+texture2D(t,vUv-vec2(e.x,0.0))+texture2D(t,vUv+vec2(0.0,e.y))+texture2D(t,vUv-vec2(0.0,e.y)))*0.125;
            c += (texture2D(t,vUv+e)+texture2D(t,vUv-e)+texture2D(t,vUv+vec2(e.x,-e.y))+texture2D(t,vUv+vec2(-e.x,e.y)))*0.0625; gl_FragColor = c; }`,
      }),
    );
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = -80;
  }

  resize(w: number, h: number) {
    const s = this.gfx.cloudScale;
    for (const t of [this.a, this.b]) t.setSize(Math.max(8, Math.round(w * s)), Math.max(8, Math.round(h * s)));
    this.lastPos.set(1e9, 0, 0);
  }

  render(cam: THREE.PerspectiveCamera) {
    const u = this.march.uniforms;
    // A cut, not a move: start the picture afresh.
    const cut = cam.position.distanceTo(this.lastPos) > 400;
    if (cut) this.since = 0;
    this.settling = Math.max(0, 16 - this.since);
    // An even average of the first frames after a cut, then a slow running one.
    u.uKeep.value = Math.min(0.9, this.since / (this.since + 1));
    this.since++;
    u.uAmb.value = 1;
    u.uFrame.value = this.frame++ % 64;
    u.uCam.value.copy(cam.position);
    u.uInvProj.value.copy(cam.projectionMatrixInverse);
    u.uInvView.value.copy(cam.matrixWorld);
    u.uHist.value = this.a.texture;
    const was = this.renderer.getRenderTarget();
    this.renderer.setRenderTarget(this.b);
    this.quad.render(this.renderer);
    this.renderer.setRenderTarget(was);
    [this.a, this.b] = [this.b, this.a];
    this.prev.multiplyMatrices(cam.projectionMatrix, cam.matrixWorldInverse);
    this.lastPos.copy(cam.position);
    const m = this.mesh.material as THREE.ShaderMaterial;
    m.uniforms.t.value = this.a.texture;
    m.uniforms.uSpread.value = (this.since < 10 ? 1.8 - this.since * 0.1 : 0.8) + 2.2 * THREE.MathUtils.clamp(1 - cam.fov / 12, 0, 1);
    // From below, hills hide clouds; from above, clouds hide the land.
    m.depthTest = cam.position.y < CLOUD_BASE - 200;
  }

  dispose() {
    this.noise.dispose();
    this.a.dispose();
    this.b.dispose();
    this.march.dispose();
    this.quad.dispose();
    this.mesh.geometry.dispose();
    (this.mesh.material as THREE.Material).dispose();
  }
}
