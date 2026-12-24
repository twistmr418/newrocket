import * as THREE from "three";
import { ATMOSPHERE, NOISE, SKY_LOOKUP } from "./glsl";
import { pass } from "./bake";
import { noise3 } from "./noise3";
import { filmBearing, filmSide, LIT } from "./shots";

/** Sunlight outside the air, in the renderer's units. */
export const SUN = 10;

/** Uniforms every outdoor shader shares. The objects are shared, so one write reaches all of them. */
export interface AirUniforms {
  [k: string]: THREE.IUniform;
  uSkyView: THREE.IUniform<THREE.Texture | null>;
  uSunDir: THREE.IUniform<THREE.Vector3>;
  uSunColour: THREE.IUniform<THREE.Color>;
  uSkyHorizon: THREE.IUniform<number>;
  uSiteAlt: THREE.IUniform<number>;
  uHaze: THREE.IUniform<number>;
  uTurbidity: THREE.IUniform<number>;
  uTime: THREE.IUniform<number>;
  uWind: THREE.IUniform<THREE.Vector2>;
}

/** Share of sunlight that reaches `h` km up through the air, for a sun at this elevation (rad). */
export function sunThrough(h: number, elevation: number, turbidity: number): THREE.Color {
  const R = 6360;
  let x = 0;
  let y = R + h;
  const dx = Math.cos(elevation);
  const dy = Math.sin(elevation);
  const b = y * dy;
  const under = b * b - (y * y - R * R);
  if (dy < 0 && under > 0) return new THREE.Color(0, 0, 0);
  const far = -b + Math.sqrt(Math.max(0, b * b - (y * y - 6460 * 6460)));
  const n = 48;
  const od = [0, 0, 0];
  for (let i = 0; i < n; i++) {
    // Finer steps in the dense air near the ground.
    const s0 = (i / n) ** 2 * far;
    const s1 = ((i + 1) / n) ** 2 * far;
    const s = (s0 + s1) / 2;
    const px = x + dx * s;
    const py = y + dy * s;
    const a = Math.hypot(px, py) - R;
    const r = Math.exp(-a / 8) * (s1 - s0);
    const m = Math.exp(-a / 1.2) * turbidity * (s1 - s0) * 4.6e-3;
    const o = Math.max(0, 1 - Math.abs(a - 25) / 15) * (s1 - s0);
    od[0] += 5.802e-3 * r + m + 0.65e-3 * o;
    od[1] += 13.558e-3 * r + m + 1.881e-3 * o;
    od[2] += 33.1e-3 * r + m + 0.085e-3 * o;
  }
  return new THREE.Color(Math.exp(-od[0]), Math.exp(-od[1]), Math.exp(-od[2]));
}

/**
 * The sky, worked out from how sunlight scatters in air of this height and
 * dustiness: noon blue, a warm low sun, twilight, and the darkening overhead
 * as the rocket climbs. Kept in small tables on the graphics card and
 * recomputed only when the sun or the altitude changes.
 */
export class Sky {
  readonly uniforms: AirUniforms;
  readonly mesh: THREE.Mesh;
  /** Reflections and ambient light, from the same sky. */
  environment: THREE.Texture | null = null;
  /** Direct light now: colour (with brightness) reaching the camera's height. */
  readonly sunLight = new THREE.Color();
  /** 0 by day to 1 at night. */
  night = 0;
  elevation = 0.8;
  private trans: THREE.WebGLRenderTarget;
  private multi: THREE.WebGLRenderTarget;
  private view: THREE.WebGLRenderTarget;
  private pmrem: THREE.PMREMGenerator;
  private envTarget: THREE.WebGLRenderTarget | null = null;
  private envScene = new THREE.Scene();
  private envMat: THREE.ShaderMaterial;
  private viewAlt = -1;
  private envAlt = -1;
  private dirty = true;

  constructor(private renderer: THREE.WebGLRenderer) {
    const rt = (w: number, h: number) =>
      new THREE.WebGLRenderTarget(w, h, { type: THREE.HalfFloatType, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false });
    this.trans = rt(256, 64);
    this.multi = rt(32, 32);
    this.view = rt(256, 160);
    this.view.texture.wrapS = THREE.RepeatWrapping;
    this.uniforms = {
      uSkyView: { value: this.view.texture },
      uSunDir: { value: new THREE.Vector3(0, 1, 0) },
      uSunColour: { value: new THREE.Color(1, 1, 1) },
      uSkyHorizon: { value: 0 },
      uSiteAlt: { value: 1190 },
      uHaze: { value: 1.05 },
      uTurbidity: { value: 1.1 },
      uTime: { value: 0 },
      uWind: { value: new THREE.Vector2(3, 0) },
    };
    this.tables();
    this.pmrem = new THREE.PMREMGenerator(renderer);

    // The dome is drawn at infinity: only the view direction matters.
    this.mesh = new THREE.Mesh(
      new THREE.PlaneGeometry(2, 2),
      new THREE.ShaderMaterial({
        depthTest: false,
        depthWrite: false,
        toneMapped: false,
        uniforms: { ...this.uniforms, uInvProj: { value: new THREE.Matrix4() }, uInvView: { value: new THREE.Matrix4() }, uNight: { value: 0 }, uHighSun: { value: new THREE.Color() }, uCirrus: { value: new THREE.Vector2(0.76, 0.60) }, uCombed: { value: new THREE.Vector2(1, 0) }, uNoise: { value: noise3(renderer) } },
        vertexShader: `varying vec2 vP; void main(){ vP = position.xy; gl_Position = vec4(position.xy, 1.0, 1.0); }`,
        fragmentShader: `precision highp sampler3D; varying vec2 vP; uniform sampler3D uNoise; uniform mat4 uInvProj; uniform mat4 uInvView; uniform float uNight; uniform float uTime; uniform vec2 uWind; uniform float uSiteAlt; uniform vec3 uHighSun; uniform vec2 uCirrus; uniform vec2 uCombed;
          ${NOISE} ${SKY_LOOKUP}
          void main(){
            vec4 p = uInvProj*vec4(vP,1.0,1.0); vec3 d = normalize((uInvView*vec4(p.xyz/p.w,0.0)).xyz);
            vec3 c = skyView(d);
            // The sun's disc, half a degree across, dimmer at its rim.
            float s = dot(d,uSunDir); float ang = acos(clamp(s,-1.0,1.0))/0.00465;
            if (ang < 1.25 && d.y > -0.02) { float mu = sqrt(max(0.0,1.0-ang*ang*0.64)); c += uSunColour*mix(18.0,60.0,mu)*(1.0-smoothstep(0.92,1.2,ang)); }
            c += uSunColour*(exp(-ang*0.11)*0.10+exp(-ang*0.028)*0.012)*smoothstep(-0.05,0.03,d.y);
            // Ice cloud, thin and combed out by the wind, 9 km up on the curve of the Earth.
            float r = 6360.0+(cameraPosition.y+uSiteAlt)*1e-3, top = 6369.2, b = r*d.y, k = b*b-r*r+top*top;
            if (d.y > uSkyHorizon && r < top) {
              float t = -b+sqrt(k); vec2 q = cameraPosition.xz*1e-3+d.xz*t+uWind*uTime*0.02; q = vec2(dot(q,uCombed),dot(q,vec2(-uCombed.y,uCombed.x)));
              vec2 w = textureLod(uNoise,vec3(q*0.006,0.6),0.0).ar-0.5; q += w*vec2(9.0,16.0);
              float n = textureLod(uNoise,vec3(q*vec2(0.0052,0.013),0.21),0.0).a*0.95+textureLod(uNoise,vec3(q*vec2(0.011,0.052),0.45),0.0).a*0.44+textureLod(uNoise,vec3(q*vec2(0.032,0.19),0.8),0.0).a*0.13;
              float a = smoothstep(uCirrus.x,uCirrus.x+uCirrus.y,n); a *= a*(3.0-2.0*a)*0.85*smoothstep(9.0,5.0,(cameraPosition.y+uSiteAlt)*1e-3)*smoothstep(420.0,120.0,t);
              float g = 0.62, ph = (1.0-g*g)/(12.566*pow(1.0+g*g-2.0*g*s,1.5));
              c += a*(uHighSun*(ph*0.62+0.055)*1.15-c*0.35)*(1.0-uNight*0.9);
            }
            if (uNight > 0.01 && d.y > 0.0) {
              vec3 q = d*260.0; vec3 i = floor(q); vec3 h = h33(i); float m = h31(i+3.7);
              float st = step(0.9945,m)*smoothstep(0.34,0.0,length(fract(q)-0.25-h*0.5))*(0.35+1.6*pow(h.x,6.0));
              vec3 band = normalize(vec3(0.35,0.55,-0.76)); float mw = exp(-pow(dot(d,band)*3.4,2.0))*fbm3(d*7.0,5);
              c += (mix(vec3(1.0,0.82,0.65),vec3(0.75,0.86,1.0),h.y)*st*0.9 + vec3(0.034,0.038,0.052)*mw*mw*2.0)*uNight*smoothstep(0.0,0.2,d.y);
            }
            gl_FragColor = vec4(c,1.0);
          }`,
      }),
    );
    this.mesh.frustumCulled = false;
    this.mesh.renderOrder = -100;
    this.mesh.onBeforeRender = (_r, _s, cam) => {
      const u = (this.mesh.material as THREE.ShaderMaterial).uniforms;
      u.uInvProj.value.copy((cam as THREE.PerspectiveCamera).projectionMatrixInverse);
      u.uInvView.value.copy(cam.matrixWorld);
      u.uNight.value = this.night;
      // Combed across the film's view, so it lies in long level bands behind the rocket.
      const across = filmBearing(this.uniforms.uSunDir.value) + filmSide(this.uniforms.uSunDir.value) * LIT + Math.PI / 2 + 0.22;
      u.uCombed.value.set(Math.cos(across), Math.sin(across));
      // Up there the sun is still clear of the haze.
      u.uHighSun.value.copy(sunThrough(9.2, Math.max(this.elevation, -0.05), this.uniforms.uTurbidity.value)).multiplyScalar(SUN * (1 - this.night));
    };

    // What shiny parts reflect: the sky above, the sunlit playa below.
    this.envMat = new THREE.ShaderMaterial({
      side: THREE.BackSide,
      depthWrite: false,
      toneMapped: false,
      uniforms: { ...this.uniforms, uGround: { value: new THREE.Color() }, uAmbient: { value: new THREE.Color() }, uCloudy: { value: 0.42 } },
      vertexShader: `varying vec3 vD; void main(){ vD = position; gl_Position = projectionMatrix*modelViewMatrix*vec4(position,1.0); }`,
      fragmentShader: `varying vec3 vD; uniform vec3 uGround; uniform vec3 uAmbient; uniform float uCloudy; ${SKY_LOOKUP}
        void main(){ vec3 d = normalize(vD); vec3 c = skyView(vec3(d.x,max(d.y,0.004),d.z));
          
          // Thin cloud and dust whiten and lift the light from above.
          c = mix(c,uSunColour*0.105+vec3(dot(c,vec3(0.3,0.5,0.2))),uCloudy*smoothstep(0.0,0.25,d.y));
          c += uSunColour*exp(-acos(clamp(dot(d,uSunDir),-1.0,1.0))*9.0)*0.10*step(0.0,d.y);
          vec3 g = mix(c,uGround,smoothstep(0.0,-0.16,d.y)); gl_FragColor = vec4((d.y < 0.0 ? g : c)+uAmbient,1.0); }`,
    });
    this.envScene.add(new THREE.Mesh(new THREE.SphereGeometry(50, 64, 48), this.envMat));
  }

  /** The tables that depend only on the air itself. */
  private tables() {
    const u = this.uniforms;
    pass(
      this.renderer, this.trans,
      `varying vec2 vUv; ${ATMOSPHERE}
       void main(){ float mu = tan((vUv.x*2.0-1.0)*1.3866)/5.35; mu = clamp(mu,-1.0,1.0); float h = vUv.y*vUv.y*100.0;
         vec3 o = vec3(0.0,RG+h,0.0); vec3 d = vec3(sqrt(max(0.0,1.0-mu*mu)),mu,0.0);
         float t = hitSphere(o,d,RT); if (hitSphere(o,d,RG-0.01) > 0.0 && mu < 0.0) { gl_FragColor = vec4(0.0,0.0,0.0,1.0); return; }
         vec3 od = vec3(0.0); const int N = 48; for (int i = 0; i < N; i++) { float a = float(i)/float(N), b = float(i+1)/float(N); a *= a; b *= b; float s = (a+b)*0.5*t;
           vec3 sR, e; float sM; medium(max(0.0,length(o+d*s)-RG),sR,sM,e); od += e*(b-a)*t; }
         gl_FragColor = vec4(exp(-od),1.0); }`,
      { uTurbidity: u.uTurbidity },
    );
    // Light that has bounced more than once.
    pass(
      this.renderer, this.multi,
      `varying vec2 vUv; ${ATMOSPHERE} uniform sampler2D uTrans;
       void main(){ float mu = vUv.x*2.0-1.0; float h = max(0.001,vUv.y*vUv.y*100.0); vec3 o = vec3(0.0,RG+h,0.0); vec3 sun = vec3(sqrt(max(0.0,1.0-mu*mu)),mu,0.0);
         vec3 L2 = vec3(0.0), F = vec3(0.0);
         for (int j = 0; j < 64; j++) { float a = float(j)+0.5; float cz = 1.0-2.0*a/64.0; float sz = sqrt(1.0-cz*cz); float ph = a*2.39996; vec3 d = vec3(sz*cos(ph),cz,sz*sin(ph));
           float tg = hitSphere(o,d,RG); float t = tg > 0.0 ? tg : hitSphere(o,d,RT); vec3 T = vec3(1.0); const int N = 20; float dt = t/float(N);
           for (int i = 0; i < N; i++) { vec3 p = o+d*(float(i)+0.5)*dt; float hp = length(p)-RG; vec3 sR, e; float sM; medium(max(0.0,hp),sR,sM,e); vec3 st = exp(-e*dt);
             vec3 sc = sR+sM; vec3 Ts = texture2D(uTrans,transUv(hp,dot(normalize(p),sun))).rgb; vec3 fac = (1.0-st)/max(e,vec3(1e-7));
             L2 += T*sc*Ts*fac/(4.0*PI_A); F += T*sc*fac; T *= st; }
           if (tg > 0.0) { vec3 n = normalize(o+d*tg); L2 += T*texture2D(uTrans,transUv(0.0,dot(n,sun))).rgb*max(0.0,dot(n,sun))*0.3/PI_A; } }
         L2 /= 64.0; F /= 64.0; gl_FragColor = vec4(L2/(1.0-min(F,vec3(0.98))),1.0); }`,
      { uTurbidity: u.uTurbidity, uTrans: { value: this.trans.texture } },
    );
  }

  private renderView(h: number) {
    const horizon = -Math.acos(6360 / (6360 + Math.max(0.0005, h)));
    this.uniforms.uSkyHorizon.value = horizon;
    pass(
      this.renderer, this.view,
      `varying vec2 vUv; ${ATMOSPHERE} uniform sampler2D uTrans; uniform sampler2D uMulti; uniform vec3 sun; uniform float alt; uniform float hor; uniform float power; uniform vec3 night;
       void main(){
         float v = vUv.y*2.0-1.0; float span = v < 0.0 ? 1.5707963+hor : 1.5707963-hor; float el = hor+sign(v)*v*v*span; float az = (vUv.x-0.5)*6.2831853;
         vec3 d = vec3(cos(el)*cos(az),sin(el),cos(el)*sin(az)); vec3 o = vec3(0.0,RG+alt,0.0);
         float tg = hitSphere(o,d,RG); if (el > hor) tg = -1.0; float t = tg > 0.0 ? tg : hitSphere(o,d,RT);
         float c = dot(d,sun); float pr = phaseR(c), pm = phaseM(c); vec3 L = vec3(0.0), T = vec3(1.0); const int N = 40;
         for (int i = 0; i < N; i++) { float a = float(i)/float(N), b = float(i+1)/float(N); a *= a; b *= b; float dt = (b-a)*t; vec3 p = o+d*(a+b)*0.5*t; float r = length(p); float h = max(0.0,r-RG);
           vec3 sR, e; float sM; medium(h,sR,sM,e); float mu = dot(p/r,sun); vec3 st = exp(-e*dt);
           vec3 Ts = texture2D(uTrans,transUv(h,mu)).rgb*smoothstep(-0.02,0.02,mu+sqrt(max(0.0,1.0-(RG*RG)/(r*r))));
           vec3 S = Ts*(sR*pr+sM*pm) + texture2D(uMulti,vec2(mu*0.5+0.5,sqrt(h/100.0))).rgb*(sR+sM);
           L += T*S*(1.0-st)/max(e,vec3(1e-7)); T *= st; }
         if (tg > 0.0) { vec3 n = normalize(o+d*tg); float mu = dot(n,sun); L += T*vec3(0.42,0.36,0.27)/PI_A*(texture2D(uTrans,transUv(0.0,mu)).rgb*max(mu,0.0)+0.08*smoothstep(-0.1,0.3,mu)); }
         vec3 dark = night*(0.55+0.45*exp(-max(el,0.0)*5.0));
         gl_FragColor = vec4(L*power+dark,1.0); }`,
      {
        uTurbidity: this.uniforms.uTurbidity, uTrans: { value: this.trans.texture }, uMulti: { value: this.multi.texture },
        sun: { value: this.trueSun }, alt: { value: Math.max(0.0005, h) }, hor: { value: horizon }, power: { value: SUN },
        night: { value: new THREE.Color(0.0045, 0.0068, 0.0125).multiplyScalar(1 + this.night * 1.2) },
      },
    );
    this.viewAlt = h;
  }

  private trueSun = new THREE.Vector3(0, 1, 0);

  /** Aim the sun (radians; azimuth clockwise from north, north is −z). */
  setSun(elevation: number, azimuth: number) {
    const dir = (el: number) => new THREE.Vector3(Math.sin(azimuth) * Math.cos(el), Math.sin(el), -Math.cos(azimuth) * Math.cos(el)).normalize();
    this.elevation = elevation;
    this.trueSun.copy(dir(elevation));
    const t = Math.min(1, Math.max(0, (-0.03 - elevation) / 0.13));
    this.night = t * t * (3 - 2 * t);
    // After dark the light comes from a moon on the same bearing, higher up.
    this.uniforms.uSunDir.value.copy(this.night > 0.5 ? dir(Math.max(0.6, -elevation)) : this.trueSun);
    this.dirty = true;
  }

  setSite(altitude: number) {
    this.uniforms.uSiteAlt.value = altitude;
    this.dirty = true;
  }

  /** Bring the sky up to date for a camera `y` metres above the pad. True when the reflections changed. */
  update(y: number): boolean {
    const u = this.uniforms;
    const h = Math.max(0, y + u.uSiteAlt.value) / 1000;
    if (this.dirty || Math.abs(h - this.viewAlt) > 0.03 + 0.03 * this.viewAlt) this.renderView(h);
    if (!this.dirty && Math.abs(h - this.envAlt) < 0.4 + 0.12 * this.envAlt) return false;
    this.dirty = false;
    this.envAlt = h;
    const direct = sunThrough(h, Math.max(this.elevation, -0.02), u.uTurbidity.value).multiplyScalar(SUN);
    const moon = new THREE.Color(0.055, 0.072, 0.11).multiplyScalar(2.2);
    this.sunLight.copy(direct).multiplyScalar(1 - this.night).add(moon.multiplyScalar(this.night));
    // The sun fades as it sets behind the hills.
    if (this.night < 0.5) this.sunLight.multiplyScalar(THREE.MathUtils.smoothstep(this.elevation, -0.02, 0.035));
    u.uSunColour.value.copy(this.night > 0.5 ? new THREE.Color(0, 0, 0) : this.sunLight);
    const cos = Math.max(0, this.uniforms.uSunDir.value.y);
    const bounce = new THREE.Color(0.40, 0.335, 0.25).multiplyScalar(1 / Math.PI);
    const day = 1 - this.night;
    (this.envMat.uniforms.uGround.value as THREE.Color)
      .copy(this.sunLight).multiplyScalar(cos)
      .add(new THREE.Color(0.55, 0.8, 1.25).multiplyScalar(1.1 * day * Math.min(1, Math.max(0.02, this.elevation * 2.2 + 0.1))))
      .add(new THREE.Color(0.02, 0.026, 0.04).multiplyScalar(this.night))
      .multiply(bounce);
    this.envMat.uniforms.uCloudy.value = 0.42 * Math.exp(-Math.max(0, y) / 6000);
    (this.envMat.uniforms.uAmbient.value as THREE.Color).setRGB(0.012, 0.016, 0.028).multiplyScalar(this.night);
    const old = this.envTarget;
    this.envTarget = this.pmrem.fromScene(this.envScene, 0, 0.1, 100);
    this.environment = this.envTarget.texture;
    old?.dispose();
    return true;
  }
}
