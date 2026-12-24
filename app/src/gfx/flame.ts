import * as THREE from "three";
import { NOISE } from "./glsl";
import type { FxUniforms } from "./pipeline";
import type { Burn } from "./propellant";

/**
 * The flame, marched through as a glowing volume in the rocket's own
 * coordinates: a bright core with standing shock cells, breaking into
 * turbulence that burns out towards the tail. Its length follows the thrust.
 */
export class Flame {
  /** Follows the rocket; add to the effects scene. */
  readonly group = new THREE.Group();
  readonly haze = new THREE.Group();
  readonly light: THREE.PointLight;
  private mats: THREE.ShaderMaterial[] = [];
  private hazeMats: THREE.ShaderMaterial[] = [];
  readonly full: number;

  constructor(nozzles: readonly (readonly [number, number, number, number])[], maxThrust: number, private burn: Burn, fx: FxUniforms, steps: number) {
    const each = maxThrust / Math.max(1, nozzles.length);
    // Flames of composite motors run to roughly this length at full thrust.
    this.full = THREE.MathUtils.clamp(0.026 * Math.sqrt(each) * burn.length, 0.05, 6);
    for (const [x, y, z, re] of nozzles.slice(0, 9)) {
      const L = this.full;
      const R = Math.max(re * 4.2, L * 0.16);
      const g = new THREE.CylinderGeometry(R, R, L * 1.15, 24, 1);
      const m = new THREE.ShaderMaterial({
        defines: { STEPS: steps },
        uniforms: {
          ...fx, uT: { value: 0 }, uF: { value: 0 }, uL: { value: L }, uRe: { value: re }, uR: { value: R }, uInv: { value: new THREE.Matrix4() }, uScale: { value: 1 },
          uCore: { value: new THREE.Vector3(...burn.core) }, uMid: { value: new THREE.Vector3(...burn.mid) }, uTail: { value: new THREE.Vector3(...burn.tail) },
        },
        side: THREE.BackSide, transparent: true, depthTest: false, depthWrite: false, toneMapped: false,
        blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
        vertexShader: `varying vec3 vE; varying float vZ; uniform mat4 uInv; void main(){ vec4 w = modelMatrix*vec4(position,1.0); vE = (uInv*w).xyz; vec4 v = viewMatrix*w; vZ = -v.z; gl_Position = projectionMatrix*v; }`,
        fragmentShader: `
          varying vec3 vE; varying float vZ; uniform float uT; uniform float uF; uniform float uL; uniform float uRe; uniform float uR; uniform mat4 uInv; uniform vec3 uCore; uniform vec3 uMid; uniform vec3 uTail;
          uniform sampler2D uDepth; uniform vec2 uFxSize; uniform float uNear; uniform float uFar; ${NOISE}
          void main(){
            if (uF < 0.004) discard;
            // Into the flame's own space: exit at the origin, y down the jet.
            // Distances run from the far side of the flame's box, not from the camera:
            // through a long lens that is hundreds of metres off, too far for exact sums.
            vec3 o = vE, d = vE-(uInv*vec4(cameraPosition,1.0)).xyz; float far = length(d); d /= far;
            float H = uL*1.15; o.y = -o.y; d.y = -d.y;
            float a = dot(d.xz,d.xz), b = dot(o.xz,d.xz), c = dot(o.xz,o.xz)-uR*uR; float q = b*b-a*c; if (q < 0.0) discard; q = sqrt(q);
            float t0 = a > 1e-8 ? (-b-q)/a : -1e9, t1 = a > 1e-8 ? (-b+q)/a : 1e9; float y0 = (0.0-o.y)/d.y, y1 = (H-o.y)/d.y; t0 = max(max(t0,min(y0,y1)),-far); t1 = min(t1,max(y0,y1));
            float dp = texture2D(uDepth,gl_FragCoord.xy/uFxSize).r; if (dp < 1.0) t1 = min(t1,far*((uNear*uFar/(uFar-dp*(uFar-uNear)))/vZ-1.0));
            if (t1 <= t0) discard;
            float L = uL*mix(0.35,1.0,sqrt(uF)); float dt = (t1-t0)/float(STEPS); float j = h21(gl_FragCoord.xy+fract(uT*7.0)*91.0);
            vec3 C = vec3(0.0); float A = 0.0;
            for (int i = 0; i < STEPS; i++) { vec3 p = o+d*(t0+(float(i)+j)*dt); float s = p.y/L; if (s > 1.0) continue; float rho = length(p.xz);
              // Spreads as it mixes, then burns away to a ragged tail.
              float w = uRe*(1.02+0.55*sqrt(s)*1.3)+L*0.085*s; w *= 1.0-0.55*smoothstep(0.5,1.0,s);
              float n = fbm3(vec3(p.xz/uRe*0.55,p.y/uRe*0.20-uT*34.0),4)*1.07; float n2 = vnoise3(vec3(p.xz/uRe*0.2+3.0,p.y/uRe*0.07-uT*17.0));
              float k = 1.0-rho/w+(n-0.5)*(0.35+2.6*s)+(n2-0.5)*1.3*s; float body = smoothstep(0.0,0.42+0.4*s,k)*(1.0-smoothstep(0.62,1.0,s+(n-0.5)*0.5));
              float core = exp(-rho*rho/(uRe*uRe*(0.30+1.1*s)))*(1.0-smoothstep(0.08,0.52,s));
              float cell = p.y/(uRe*2.9); float dia = pow(0.5+0.5*cos(6.2831853*(cell-0.55)),4.0)*exp(-cell*0.55)*exp(-rho*rho/(uRe*uRe*0.16));
              vec3 col = mix(uMid,uTail,smoothstep(0.10,0.72,s+(0.5-n)*0.35)); float hot = 1.0-smoothstep(0.0,0.75,s);
              vec3 em = col*body*(5.0+15.0*hot*hot)+uCore*(core*34.0+dia*70.0);
              // Hot gas and smoke just round the flame glow with its light.
              em += uMid*exp(-rho*rho/(uRe*uRe*(5.0+9.0*s)))*(1.0-smoothstep(0.1,0.7,s))*0.55;
              C += (1.0-A)*em*dt/uRe*0.34; A += (1.0-A)*body*dt/uRe*0.10; }
            gl_FragColor = vec4(C*smoothstep(0.0,0.12,uF)*(0.55+0.45*uF),min(A,0.85)); }`,
      });
      const mesh = new THREE.Mesh(g, m);
      mesh.position.set(x, y - (L * 1.15) / 2, z);
      mesh.userData.exit = new THREE.Vector3(x, y, z);
      mesh.frustumCulled = false;
      mesh.renderOrder = 2;
      this.group.add(mesh);
      this.mats.push(m);
    }
    // Hot gas bends the light behind it, well past the visible flame.
    const h0 = nozzles[0];
    if (h0) {
      const L = this.full * 3.2;
      const m = new THREE.ShaderMaterial({
        uniforms: { ...fx, uT: { value: 0 }, uF: { value: 0 }, uL: { value: L }, uW: { value: this.full * 0.34 }, uA: { value: new THREE.Vector3() }, uB: { value: new THREE.Vector3() }, uGain: { value: 1 } },
        transparent: true, depthTest: false, depthWrite: false, toneMapped: false, blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneFactor,
        // A strip along the jet that always faces the camera.
        vertexShader: `uniform vec3 uA; uniform vec3 uB; uniform float uW; varying vec2 vP; varying float vZ;
          void main(){ vec3 a = (viewMatrix*vec4(uA,1.0)).xyz, b = (viewMatrix*vec4(uB,1.0)).xyz; vec3 d = b-a; vec2 s = normalize(vec2(-d.y,d.x)+1e-5); float t = position.y; vec3 p = mix(a,b,t); p.xy += s*position.x*uW*(0.35+t); vP = vec2(position.x,t); vZ = -p.z; gl_Position = projectionMatrix*vec4(p,1.0); }`,
        fragmentShader: `varying vec2 vP; varying float vZ; uniform float uT; uniform float uF; uniform float uGain; uniform sampler2D uDepth; uniform vec2 uFxSize; uniform float uNear; uniform float uFar; ${NOISE}
          void main(){ float d = texture2D(uDepth,gl_FragCoord.xy/uFxSize).r; float z = d >= 1.0 ? 1e9 : uNear*uFar/(uFar-d*(uFar-uNear)); if (z < vZ) discard;
            vec2 q = vec2(vP.x*2.6,vP.y*13.0-uT*26.0); vec2 n = vec2(fbm(q,3),fbm(q+7.7,3))-0.44; float f = (1.0-vP.x*vP.x)*smoothstep(0.0,0.12,vP.y)*(1.0-smoothstep(0.35,1.0,vP.y));
            gl_FragColor = vec4(n*f*uF*uGain,0.0,0.0); }`,
      });
      const g = new THREE.PlaneGeometry(2, 1, 1, 12);
      g.translate(0, 0.5, 0);
      const strip = new THREE.Mesh(g, m);
      strip.frustumCulled = false;
      this.haze.add(strip);
      this.hazeMats.push(m);
      this.haze.userData.exit = new THREE.Vector3(h0[0], h0[1], h0[2]);
      this.haze.userData.length = L;
    }
    this.light = new THREE.PointLight(new THREE.Color(...burn.mid), 0, 40, 2);
    this.group.visible = this.haze.visible = false;
  }

  /** `share`: thrust now over peak thrust; `at`: the rocket's own frame in the world. */
  update(share: number, t: number, at: THREE.Matrix4, cam: THREE.PerspectiveCamera) {
    const on = share > 0.004;
    this.group.visible = this.haze.visible = on;
    // The light stays in the scene (switching it off would rebuild every material).
    this.light.intensity = on ? this.full * this.full * 45 * share * (0.88 + 0.12 * Math.sin(t * 190) * Math.sin(t * 67)) : 0;
    if (!on) return;
    this.group.matrixAutoUpdate = false;
    this.group.matrix.copy(at);
    this.group.updateMatrixWorld(true);
    this.group.children.forEach((c, i) => {
      const u = this.mats[i].uniforms;
      u.uT.value = t % 60;
      u.uF.value = share;
      const e = c.userData.exit as THREE.Vector3;
      (u.uInv.value as THREE.Matrix4).copy(at).multiply(new THREE.Matrix4().makeTranslation(e)).invert();
    });
    const a = this.haze.userData.exit as THREE.Vector3 | undefined;
    if (a) {
      const u = this.hazeMats[0].uniforms;
      (u.uA.value as THREE.Vector3).copy(a).applyMatrix4(at);
      (u.uB.value as THREE.Vector3).copy(a).setY(a.y - this.haze.userData.length).applyMatrix4(at);
      u.uT.value = t % 60;
      u.uF.value = Math.sqrt(share);
      // The same bend looks smaller from farther off.
      const d = (u.uA.value as THREE.Vector3).distanceTo(cam.position);
      u.uGain.value = Math.min(0.02, (0.05 * this.full) / (d * Math.tan(THREE.MathUtils.degToRad(cam.fov / 2))));
      this.light.position.copy(a).setY(a.y - this.full * 0.32).applyMatrix4(at);
    }
  }

  get glow(): THREE.Color {
    return new THREE.Color(...this.burn.mid);
  }

  dispose() {
    for (const g of [this.group, this.haze]) g.traverse((o) => (o as THREE.Mesh).geometry?.dispose());
    for (const m of [...this.mats, ...this.hazeMats]) m.dispose();
    this.light.dispose();
  }
}
