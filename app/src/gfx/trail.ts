import * as THREE from "three";
import { AERIAL, SKY_LOOKUP } from "./glsl";
import { noise3 } from "./noise3";
import type { FxUniforms } from "./pipeline";
import type { AirUniforms } from "./sky";

const N = 1024;

/** The climb under power, which lays the trail. */
export interface TrailSource {
  /** Where the nozzle is at flight time t, m. */
  exit: (t: number) => THREE.Vector3;
  speed: (t: number) => number;
  /** Thrust now over peak thrust. */
  share: (t: number) => number;
  wind: (h: number) => THREE.Vector2;
  ignition: number;
  burnout: number;
  /** Peak thrust, N. */
  thrust: number;
  smoke: [number, number, number];
  /** How much smoke, 1 for a typical white-smoke motor. */
  amount: number;
}

/** The trail's place and size, shared with the ground it throws its shadow on. */
export const trailUniforms = {
  tTrail: { value: null as THREE.Texture | null },
  /** Exit height at ignition, height of the trail's top (m), size factor, amount of smoke. */
  uTrail: { value: new THREE.Vector4(0, 1, 1, 0) },
  /** Flight time; time of ignition. */
  uTrailT: { value: new THREE.Vector2(0, 0) },
};

/** Where the trail is at a height: its centre, radius, age and thickness. Lengths in metres. */
export const TRAIL = /* glsl */ `
uniform highp sampler2D tTrail; uniform vec4 uTrail; uniform vec2 uTrailT;
vec4 trailRow(float y, int row){ float k = sqrt(clamp((y-uTrail.x)/(uTrail.y-uTrail.x),0.0,1.0))*${(N - 1).toFixed(1)}; int i = int(k); return mix(texelFetch(tTrail,ivec2(i,row),0),texelFetch(tTrail,ivec2(min(i+1,${N - 1}),row),0),k-float(i)); }
float trailSize(float a){ return 0.028+0.42*(1.0-exp(-a*3.2))+0.34*a/sqrt(a+0.22)+0.035*a; }
bool trailAt(float y, out vec2 c, out float r, out float a, out float sg, out vec2 w){
  c = w = vec2(0.0); r = a = sg = 0.0; if (uTrail.w <= 0.0 || y >= uTrail.y || y < 0.0) return false;
  float yy = max(y,uTrail.x+0.01); vec4 k = trailRow(yy,0); a = uTrailT.x-k.x; if (a <= 0.0) return false; vec4 m = trailRow(yy,1); w = m.xy;
  float K = uTrail.z; r = K*(trailSize(a)+0.15*(1.0-exp(-a*k.y*0.30/K)));
  c = k.zw+w*a*(1.0-exp(-a));
  // Slow meanders as eddies bend it.
  float b = 0.55*K*(1.0-exp(-a*0.6)); float q = y/K; c += b*vec2(sin(q*0.21+1.0)+0.6*sin(q*0.077+a*0.2),cos(q*0.17)+0.6*sin(q*0.063+2.0));
  sg = min(15.0/K,250.0*K/(max(k.y,22.0)*r*r))*exp(-a*0.05)*(1.0-smoothstep(24.0,55.0,a))*m.z*(0.04+0.96*smoothstep(0.10,2.2,a*k.y/K))*uTrail.w; return true; }
/** The cloud thrown out over the ground at ignition: ring radius and thickness. */
void blast(float t, out float R, out float rr){ float K = uTrail.z; R = K*(0.18+2.9*(1.0-exp(-t*2.6))+1.15*pow(max(t,0.0),0.62)); rr = K*(0.07+0.62*(1.0-exp(-t*2.4))+0.20*sqrt(max(t,0.0))); }
`;

/** How much sunlight the trail leaves at a point on the ground. */
export const TRAIL_SHADE = /* glsl */ `
float trailShade(vec3 p, vec3 sun){
  if (uTrail.w <= 0.0) return 1.0; float od = 0.0; vec2 h = normalize(sun.xz); float K = uTrail.z; vec2 c, w; float r, a, sg;
  // Where the ray to the sun passes the trail; twice, as the trail leans.
  vec2 at = vec2(0.0); float y = 0.0; for (int i = 0; i < 2; i++) { float al = dot(at-p.xz,h); if (al <= 0.0) break; y = p.y+sun.y*al/max(length(sun.xz),1e-3); if (trailAt(y,c,r,a,sg,w)) at = c; }
  if (y > 0.0 && trailAt(y,c,r,a,sg,w)) { float d = dot(p.xz-c,vec2(-h.y,h.x)); od += sg*r*1.1*exp(-d*d/(r*r)*2.2); }
  float t = uTrailT.x-uTrailT.y; if (t > 0.0 && length(p.xz) < 60.0*K) { float R, rr; blast(t,R,rr); vec2 q = p.xz+h*rr*min(3.0,0.6/max(sun.y,0.1)); float l = length(q); od += 4.0*exp(-t*0.1)*uTrail.w*smoothstep(0.0,0.1,t)*(1.0-smoothstep(R,R+rr*1.4,l)); }
  return 0.10+0.90*exp(-od*0.7); }
`;

/**
 * The exhaust trail as a body of smoke with real thickness: marched through
 * along each line of sight, lit by the sun through its own depth. Its line
 * is the simulator's path; how it spreads, thins and drifts are formulas of
 * the time since it left the nozzle, so any moment can be shown.
 */
export class Trail {
  readonly mesh: THREE.Mesh;
  readonly uniforms: Record<string, THREE.IUniform>;
  private table: THREE.DataTexture;
  private until: number;

  /** Whether this climb suits a trail told by height: always upwards while it burns. */
  static fits(s: TrailSource): boolean {
    let last = s.exit(s.ignition).y;
    const from = last;
    const n = 60;
    for (let i = 1; i <= n; i++) {
      const y = s.exit(s.ignition + ((s.burnout - s.ignition) * i) / n).y;
      if (y < last - 0.05) return false;
      last = y;
    }
    const [a, b] = [s.exit(s.ignition), s.exit(s.burnout)];
    return last - from > 8 && Math.hypot(b.x - a.x, b.z - a.z) < (last - from) * 0.9;
  }

  constructor(renderer: THREE.WebGLRenderer, s: TrailSource, air: AirUniforms, fx: FxUniforms) {
    const fine = 6000;
    const ts = new Float64Array(fine + 1);
    const ys = new Float64Array(fine + 1);
    for (let i = 0; i <= fine; i++) {
      ts[i] = s.ignition + ((s.burnout - s.ignition) * i) / fine;
      ys[i] = Math.max(s.exit(ts[i]).y, (ys[i - 1] ?? -Infinity) + 1e-7);
    }
    const [y0, y1] = [ys[0], ys[fine]];
    const d = new Float32Array(N * 2 * 4);
    for (let i = 0, k = 0; i < N; i++) {
      const y = y0 + (i / (N - 1)) ** 2 * (y1 - y0);
      while (k < fine - 1 && ys[k + 1] < y) k++;
      const t = ts[k] + (ts[k + 1] - ts[k]) * THREE.MathUtils.clamp((y - ys[k]) / (ys[k + 1] - ys[k]), 0, 1);
      const p = s.exit(t);
      const w = s.wind(y);
      d.set([t, s.speed(t), p.x, p.z], i * 4);
      d.set([w.x, w.y, Math.sqrt(Math.max(0, s.share(t))) * (i === N - 1 ? 0 : 1), 0], (N + i) * 4);
    }
    this.table = new THREE.DataTexture(d, N, 2, THREE.RGBAFormat, THREE.FloatType);
    this.table.needsUpdate = true;
    this.until = s.burnout + 60;
    trailUniforms.tTrail.value = this.table;
    trailUniforms.uTrail.value.set(y0, y1, THREE.MathUtils.clamp(Math.sqrt(s.thrust / 1100), 0.25, 3), 0);
    this.amount = s.amount;
    trailUniforms.uTrailT.value.set(0, s.ignition);

    this.uniforms = {
      ...air, ...fx, ...trailUniforms,
      uNoise: { value: noise3(renderer) }, uInvProj: { value: new THREE.Matrix4() }, uInvView: { value: new THREE.Matrix4() }, uFwd: { value: new THREE.Vector3() },
      uAmb: { value: new THREE.Color() }, uSmoke: { value: new THREE.Color(...s.smoke) }, uNozzle: { value: new THREE.Vector3() },
      uFlame: { value: new THREE.Vector3() }, uFlameCol: { value: new THREE.Color(0, 0, 0) }, uPxAngle: { value: 0.001 }, uSteps: { value: 0 }, uLights: { value: new THREE.Vector3() },
    };
    const m = new THREE.ShaderMaterial({
      uniforms: this.uniforms, transparent: true, depthTest: false, depthWrite: false, toneMapped: false,
      blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor, blendSrcAlpha: THREE.OneFactor, blendDstAlpha: THREE.OneMinusSrcAlphaFactor,
      vertexShader: `varying vec2 vP; void main(){ vP = position.xy; gl_Position = vec4(position.xy,0.0,1.0); }`,
      fragmentShader: `
        precision highp sampler3D;
        varying vec2 vP; uniform sampler3D uNoise; uniform mat4 uInvProj; uniform mat4 uInvView; uniform vec3 uFwd; uniform sampler2D uDepth; uniform vec2 uFxSize; uniform float uNear; uniform float uFar;
        uniform vec3 uAmb; uniform vec3 uSmoke; uniform vec3 uFlame; uniform vec3 uFlameCol; uniform vec3 uNozzle; uniform float uPxAngle; uniform vec2 uWind; uniform int uSteps; uniform vec3 uLights;
        ${SKY_LOOKUP} ${AERIAL} ${TRAIL}
        float hg(float c, float g){ return (1.0-g*g)/(12.566*pow(1.0+g*g-2.0*g*c,1.5)); }
        float cn(float e){ return smoothstep(0.22,0.80,e); }
        float gap;
        // Thickness of the smoke at a point, 1/m. \`gap\`: how far away the nearest smoke is at least.
        float dens(vec3 p, bool lo, out float dust){
          dust = 0.0; gap = 1e9; float D = 0.0, K = uTrail.z; vec2 c, w; float r, a, sg;
          if (trailAt(p.y,c,r,a,sg,w)) { float d = length(p.xz-c); gap = max(0.0,(d-r*1.9)*0.8);
            if (d < r*2.0) { vec3 q = (p-vec3(w.x*a,-0.25*a,w.y*a))/K; float g1 = textureLod(uNoise,vec3(q.x*0.05,q.y*0.105,q.z*0.05),0.0).a;
              r *= 1.0+(smoothstep(0.25,0.75,g1)-0.42)*smoothstep(0.0,0.8,a); r *= 1.0+0.5*exp(-p.y*0.7/K); float f = 0.42/(0.35+0.65*min(1.0,a*1.2)); gap = max(0.0,(d-r*1.42)*0.8);
              if (gap <= 0.0) {
              vec4 n = textureLod(uNoise,q*0.26*f+vec3(0.0,0.0,a*0.012),0.0); float e = n.r*0.55+n.g*0.45;
              if (!lo) { vec4 m = textureLod(uNoise,q*0.83*f+vec3(0.3,a*0.03,0.0),0.0), m2 = textureLod(uNoise,q*2.35*f+vec3(0.1,a*0.05,0.6),0.0); e = e*0.60+(m.b*0.6+m.r*0.4)*0.28+(m2.b*0.6+m2.a*0.4)*0.17-0.025; }
              e = cn(e); float k = 1.0-d/r; float v = k*1.25-0.05+(e-0.55)*mix(0.62,1.25,smoothstep(0.0,0.5,a)); D = sg*smoothstep(0.02,0.30,v)*(0.35+0.65*smoothstep(0.2,0.9,v)); } } }
          else gap = max(0.0,p.y-min(uNozzle.y,uTrail.y))+0.04*K;
          float t = uTrailT.x-uTrailT.y;
          if (t > 0.0 && uTrail.w > 0.0) { float R, rr; blast(t,R,rr); vec3 g = p-vec3(uWind.x,0.0,uWind.y)*t*0.8; float l = length(g.xz); vec2 dir = g.xz/max(l,1e-3); l /= 1.0+0.28*dir.x;
            gap = min(gap,max(max(l-(R+rr*1.7)*1.3,p.y-rr*2.5),0.0)*0.75);
            if (l < (R+rr*1.7)*1.35 && p.y < rr*2.4) {
              { vec4 m = textureLod(uNoise,vec3(dir.x*0.23,0.21+t*0.012,dir.y*0.23),0.0); float a1 = smoothstep(0.25,0.75,m.r), a2 = smoothstep(0.2,0.8,m.a), o = smoothstep(0.0,0.35,t); R *= mix(1.0,0.76+0.46*a1,o); rr *= mix(1.0,0.55+1.05*a2,o); }
              float u = l-R, y = p.y-rr*0.62; float q = length(vec2(u*(u < 0.0 ? 0.75 : 1.0),y*1.12));
              if (l < R+rr*1.7 && p.y < rr*2.2) { float ph = 2.4*log(1.0+3.5*t), cs = cos(ph), sn = sin(ph); vec2 uw = vec2(cs*u+sn*y,-sn*u+cs*y)/K; vec3 nq = vec3(dir.x,0.0,dir.y)*(1.3+0.25*R/K+uw.x)+vec3(0.0,uw.y,0.0);
                vec4 n = textureLod(uNoise,nq*0.42,0.0); float e = n.g*0.6+n.r*0.4; if (!lo) { vec4 m = textureLod(uNoise,nq*1.37+0.4,0.0), m2 = textureLod(uNoise,nq*3.7+0.7,0.0); e = e*0.53+(m.g*0.5+m.b*0.5)*0.33+(m2.g*0.5+m2.b*0.5)*0.19-0.025; } e = cn(e);
                float k = 1.0-q/rr; float inner = (1.0-smoothstep(R*0.8,R*1.05,l))*(1.0-smoothstep(rr*0.5,rr*1.25,p.y))*0.75; k = max(k,inner-0.12);
                float v = k*1.25+(e-0.60)*1.05*smoothstep(-0.42,0.10,k); float s = k < -0.42 ? 0.0 : smoothstep(0.0,0.26,v)*(0.3+0.7*smoothstep(0.2,0.9,v));
                s *= min(13.0,3.0+16.0*exp(-t*1.6))*exp(-t*0.10)*smoothstep(0.0,0.05,t)*(1.0-smoothstep(20.0,50.0,t))*(0.35+0.65*uTrail.w)/K;
                float du = smoothstep(0.55,0.0,p.y/rr)*0.40+0.12*smoothstep(R*0.7,R*1.4,l); if (s > 0.001) { dust = du*s/(s+D); D += s; } } } }
          return D; }
        void main(){
          gl_FragColor = vec4(0.0); vec4 vp = uInvProj*vec4(vP,1.0,1.0); vec3 d = normalize((uInvView*vec4(vp.xyz/vp.w,0.0)).xyz); vec3 o = cameraPosition;
          float raw = texture2D(uDepth,vP*0.5+0.5).r; float tm = raw >= 1.0 ? 1e9 : uNear*uFar/(uFar-raw*(uFar-uNear))/max(dot(d,uFwd),1e-3);
          if (abs(d.y) < 1e-5) d.y = 1e-5; float K = uTrail.z;
          // Between the ground and the nozzle.
          float age = uTrailT.x-uTrailT.y; float R, rr; blast(max(age,0.0),R,rr); float top = max(min(uNozzle.y,uTrail.y),rr*2.5); float ta = -o.y/d.y, tb = (top-o.y)/d.y; float t0 = max(0.02,min(ta,tb)), t1 = min(tm,max(ta,tb)); if (t1 <= t0) discard;
          float j = fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(0.06711056,0.00583715)))); float cs = dot(d,uSunDir);
          vec3 C = vec3(0.0); float T = 1.0, far = 0.0, wide = 0.0; float t = t0; bool fresh = true;
          for (int i = 0; i < 200; i++) { if (i >= uSteps || t >= t1 || T < 0.012) break; vec3 p = o+d*t; float du; float D = dens(p,false,du);
            // Clear air: go straight to where the smoke could start.
            float fine = max(K*0.045,t*uPxAngle*3.0); if (gap > fine) { t += max(gap,fine)+fine*(fresh ? j : 0.0); fresh = false; continue; }
            vec2 c2, w2; float r2, a2, s2; bool in1 = trailAt(p.y,c2,r2,a2,s2,w2); float size = min(in1 ? r2 : 1e3, p.y < rr*2.5 && length(p.xz) < (R+rr*1.7)*1.6 ? rr : 1e3); if (size > 999.0) size = K*0.3; float dt = max(size*0.21,fine)*(1.0+0.6*(1.0-T))*(0.7+0.6*j); dt = min(dt,t1-t+1e-3); fresh = true;
            if (D < 0.004/K) { t += dt*1.7; continue; }
            // Sunlight on its way through the smoke to here.
            float od = 0.0, s = uLights.y*K, dm; for (int k = 0; k < 5; k++) { if (float(k) >= uLights.x) break; od += dens(p+uSunDir*s*(0.85+0.3*j),true,dm)*s*0.95; s *= uLights.z; }
            vec3 alb = mix(uSmoke*1.13,vec3(0.88,0.75,0.60),du); vec3 S = vec3(0.0); float aa = 1.0, bk = 1.0, g = 1.0; for (int k = 0; k < 4; k++) { float ph = mix(hg(cs,0.72*g),hg(cs,-0.12*g),0.42); S += aa*ph*exp(-od*bk)*uSunColour; aa *= 0.56; bk *= 0.34; g *= 0.55; }
            S *= pow(alb,vec3(1.0+od*0.2)); S += alb*uAmb*clamp(0.45+0.55*exp(-D*0.10*K),0.0,1.0);
            vec3 l = uFlame-p; float d2 = dot(l,l)/(K*K)+0.02; S += alb*uFlameCol*exp(-sqrt(d2)*0.45)/(0.5+d2*5.0);
            float e = 1.0-exp(-D*dt); C += T*e*S; far += T*e*t; wide += T*e; T *= 1.0-e; t += dt; }
          if (wide <= 0.0) discard; float al = 1.0-T; vec3 at = o+d*far/wide; vec3 hazeIn = aerial(vec3(0.0),at,o), tr = aerial(vec3(1.0),at,o)-hazeIn; gl_FragColor = vec4(C*tr+hazeIn*al,al); }`,
    });
    this.mesh = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), m);
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = 0;
    this.mesh.onBeforeRender = (_r, _s, cam) => {
      const c = cam as THREE.PerspectiveCamera;
      this.uniforms.uInvProj.value.copy(c.projectionMatrixInverse);
      this.uniforms.uInvView.value.copy(c.matrixWorld);
      c.getWorldDirection(this.uniforms.uFwd.value);
    };
  }
  private amount: number;

  /** `steps` and `lights` may change from frame to frame, as the picture is made lighter to keep up. */
  update(t: number, nozzle: THREE.Vector3, cam: THREE.PerspectiveCamera, height: number, steps: number, lights: number) {
    this.uniforms.uSteps.value = Math.max(32, steps);
    // Fewer samples towards the sun are spread wider, so the shaded side stays dark.
    const [first, ratio] = ([[0.4, 1], [0.22, 2.8], [0.16, 2.3], [0.12, 1.95], [0.1, 1.75]] as const)[Math.max(1, lights) - 1];
    this.uniforms.uLights.value.set(Math.max(1, lights), first, ratio);
    const on = t > trailUniforms.uTrailT.value.y && t < this.until;
    this.mesh.visible = on;
    trailUniforms.uTrail.value.w = on ? this.amount : 0;
    trailUniforms.uTrailT.value.x = t;
    this.uniforms.uNozzle.value.copy(nozzle);
    this.uniforms.uPxAngle.value = (2 * Math.tan(THREE.MathUtils.degToRad(cam.fov / 2))) / height;
    const c = this.uniforms.uSunColour.value as THREE.Color;
    (this.uniforms.uAmb.value as THREE.Color).setRGB(c.r * 0.06 + 0.035, c.g * 0.08 + 0.05, c.b * 0.12 + 0.09);
  }

  dispose() {
    trailUniforms.uTrail.value.w = 0;
    this.table.dispose();
    this.mesh.geometry.dispose();
    (this.mesh.material as THREE.Material).dispose();
  }
}
