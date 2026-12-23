import * as THREE from "three";
import { AERIAL, NOISE, SKY_LOOKUP } from "./glsl";
import { pass, type DetailMaps } from "./bake";
import type { Gfx } from "./quality";
import type { AirUniforms } from "./sky";

/** Half the width of the mapped country round the pad, m. */
const REACH = 42000;

/** Cloud cover (0..1) over a place, shared by the clouds and their shadows on the ground. Metres. */
export const COVER = /* glsl */ `
uniform float uCover;
float cloudCover(vec2 p, vec2 drift){
  vec2 q = (p+drift)*0.00021; float a = fbm(q,4); float b = fbm(q*0.31+7.7,3);
  // Launches wait for clear sky overhead.
  return smoothstep(1.0-uCover, 1.32-uCover, a*0.86+b*0.52)*smoothstep(2200.0,6500.0,length(p)); }
`;

/**
 * The country round the pad: a dry lake bed ringed by worn desert ranges.
 * The whole map (heights and slopes) is drawn once on the graphics card.
 */
export class Terrain {
  readonly group = new THREE.Group();
  private map: THREE.WebGLRenderTarget;
  private far: THREE.Mesh;
  private near: THREE.Mesh;
  private farProj = { value: new THREE.Matrix4() };
  readonly cover = { value: 0.42 };
  /** Marks the launch crew left round the pad. */
  private site: THREE.WebGLRenderTarget;
  /** Gullies and spurs finer than the map holds: slope, hollows and height, repeating. */
  private worn: THREE.WebGLRenderTarget;
  readonly uniforms: Record<string, THREE.IUniform>;

  constructor(renderer: THREE.WebGLRenderer, air: AirUniforms, details: DetailMaps, gfx: Gfx) {
    const n = gfx.tier === "low" ? 1024 : 2048;
    this.map = new THREE.WebGLRenderTarget(n, n, { type: THREE.HalfFloatType, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false });
    const height = `
      ${NOISE}
      vec3 nd(vec2 x){ vec2 i = floor(x), f = fract(x); vec2 u = f*f*f*(f*(f*6.0-15.0)+10.0), du = 30.0*f*f*(f*(f-2.0)+1.0);
        float a = h21(i), b = h21(i+vec2(1,0)), c = h21(i+vec2(0,1)), d = h21(i+vec2(1,1));
        return vec3(a+(b-a)*u.x+(c-a)*u.y+(a-b-c+d)*u.x*u.y, du*(vec2(b-a,c-a)+(a-b-c+d)*u.yx)); }
      // Worn ranges: ridges whose steep faces hold less fine detail, as if eroded.
      float range(vec2 p){ float v = 0.0, a = 1.0, s = 0.0; vec2 d = vec2(0.0); mat2 m = mat2(0.8,-0.6,0.6,0.8);
        for (int i = 0; i < 11; i++) { vec3 k = nd(p); float r = 1.0-abs(k.x*2.0-1.0); vec2 g = -sign(k.x*2.0-1.0)*2.0*k.yz; d += g*a*0.72; v += a*r*r/(1.0+dot(d,d)*0.62); s += a; a *= 0.48; p = m*p*2.04+3.1; }
        return v/s; }
      float ground(vec2 p){
        vec2 w = vec2(fbm(p*0.00011,4),fbm(p*0.00011+9.3,4))-0.5;
        // The lake bed is long north to south; the ranges start past its shore.
        vec2 e = vec2(p.x*1.12,p.y*0.74)+w*5200.0; float r = length(e);
        float shore = smoothstep(4300.0,15500.0,r);
        float massif = smoothstep(0.30,0.74,fbm(p*0.000085+31.7,4)*0.95+0.10);
        float hills = range(p*0.000165+vec2(3.7,1.9)+w*0.5);
        float h = shore*shore*(150.0+massif*2150.0*hills+260.0*hills);
        // Gravel fans at the foot of the hills, cut by washes.
        h += smoothstep(3800.0,8200.0,r)*(26.0+34.0*fbm(p*0.0009,5));
        return h*smoothstep(3300.0,5200.0,r); }`;
    pass(
      renderer, this.map,
      `varying vec2 vUv; ${height}
       void main(){ vec2 p = (vUv*2.0-1.0)*${REACH.toFixed(1)}; float e = ${((REACH * 2) / n).toFixed(3)}; float h = ground(p);
         float hx = ground(p+vec2(e,0.0)), hz = ground(p+vec2(0.0,e)), lx = ground(p-vec2(e,0.0)), lz = ground(p-vec2(0.0,e));
         float hollow = clamp(((hx+hz+lx+lz)*0.25-h)/e*5.0+0.5,0.0,1.0);
         gl_FragColor = vec4(h,(hx-lx)/(2.0*e),(hz-lz)/(2.0*e),hollow); }`,
    );

    const m2 = gfx.tier === "low" ? 512 : gfx.tier === "medium" ? 1024 : 2048;
    this.worn = new THREE.WebGLRenderTarget(m2, m2, { minFilter: THREE.LinearMipmapLinearFilter, magFilter: THREE.LinearFilter, generateMipmaps: true, depthBuffer: false, wrapS: THREE.RepeatWrapping, wrapT: THREE.RepeatWrapping, anisotropy: 8 });
    pass(
      renderer, this.worn,
      `varying vec2 vUv; ${NOISE}
       vec3 ndP(vec2 x, float p){ vec2 i = floor(x), f = fract(x); vec2 u = f*f*f*(f*(f*6.0-15.0)+10.0), du = 30.0*f*f*(f*(f-2.0)+1.0);
         float a = h21(mod(i,p)), b = h21(mod(i+vec2(1,0),p)), c = h21(mod(i+vec2(0,1),p)), d = h21(mod(i+vec2(1,1),p));
         return vec3(a+(b-a)*u.x+(c-a)*u.y+(a-b-c+d)*u.x*u.y, du*(vec2(b-a,c-a)+(a-b-c+d)*u.yx)); }
       float worn(vec2 uv){ float p = 5.0, v = 0.0, a = 1.0, s = 0.0; vec2 x = uv*p; vec2 d = vec2(0.0);
         vec2 w = vec2(fbmP(uv*4.0,vec2(4.0),4),fbmP(uv*4.0+3.0,vec2(4.0),4))-0.5; x += w*0.55;
         for (int i = 0; i < 8; i++) { vec3 k = ndP(x,p); float r = 1.0-abs(k.x*2.0-1.0); vec2 g = -sign(k.x*2.0-1.0)*2.0*k.yz; d += g*a*0.6; v += a*r*r/(1.0+dot(d,d)*0.45); s += a; a *= 0.5; x = x*2.0+7.0; p *= 2.0; }
         return v/s; }
       void main(){ float e = ${(1 / m2).toFixed(7)}; float h = worn(vUv), l = worn(vUv-vec2(e,0.0)), r = worn(vUv+vec2(e,0.0)), d = worn(vUv-vec2(0.0,e)), u = worn(vUv+vec2(0.0,e));
         float k = 0.105/(2.0*e); float b = clamp(0.5+((l+r+d+u)*0.25-h)*${(m2 / 28).toFixed(1)},0.0,1.0); gl_FragColor = vec4(clamp(vec2(r-l,u-d)*k*0.5+0.5,0.0,1.0),b,h); }`,
    );

    this.site = new THREE.WebGLRenderTarget(1024, 1024, { minFilter: THREE.LinearMipmapLinearFilter, magFilter: THREE.LinearFilter, generateMipmaps: true, depthBuffer: false, anisotropy: 8 });
    pass(
      renderer, this.site,
      `varying vec2 vUv; ${NOISE}
       float seg(vec2 p, vec2 a, vec2 b){ vec2 q = p-a, d = b-a; return length(q-d*clamp(dot(q,d)/dot(d,d),0.0,1.0)); }
       // Tyre marks: two worn bands with a block tread.
       float tyre(float x, float along){ float m = 0.0; for (int s = -1; s <= 1; s += 2) { float d = abs(x-float(s)*0.78); m += smoothstep(0.16,0.09,d)*(0.62+0.38*step(0.5,fract(along*7.0+d*4.0))); } return m; }
       void main(){ vec2 p = (vUv*2.0-1.0)*64.0; vec2 w = (vec2(fbm(p*0.09,3),fbm(p*0.09+4.0,3))-0.5)*5.0; vec2 q = p+w; float m = 0.0;
         float r1 = length(q-vec2(34.0,26.0))-31.0; m = max(m,tyre(r1,atan(q.y-26.0,q.x-34.0)*31.0)*0.9*smoothstep(64.0,40.0,length(p)));
         float r2 = q.x*0.42+q.y*0.91+9.5; m = max(m,tyre(r2,q.x*0.91-q.y*0.42)*0.7*(0.6+0.4*fbm(p*0.3,3)));
         float r3 = length(q-vec2(-46.0,8.0))-38.0; m = max(m,tyre(r3,atan(q.y-8.0,q.x+46.0)*38.0)*0.55);
         // Footprints and scuffs where people worked on the pad.
         float walk = smoothstep(5.5,1.2,length(p))+smoothstep(1.1,0.25,seg(p,vec2(0.0),vec2(22.0,-27.0)))*0.8;
         vec2 c = p*3.1; vec2 i = floor(c); vec2 h = h22(i); float a = h.x*6.283; vec2 f = fract(c)-0.5-(h-0.5)*0.5; f = mat2(cos(a),-sin(a),sin(a),cos(a))*f; float sole = smoothstep(1.0,0.7,length(f*vec2(3.0,8.2)));
         float feet = sole*step(0.52,h21(i+8.0))*min(walk,1.0);
         float loose = min(walk,1.0)*fbm(p*2.6,5);
         gl_FragColor = vec4(clamp(m,0.0,1.0),clamp(feet,0.0,1.0),clamp(loose,0.0,1.0),1.0); }`,
    );

    this.uniforms = {
      ...air,
      uMap: { value: this.map.texture },
      uSite: { value: this.site.texture },
      uDetail: { value: details.get("playa") },
      uWorn: { value: this.worn.texture },
      uCover: this.cover,
      /** Long lenses throw the background out of focus. */
      uSoft: { value: 0 },
      uDrift: { value: new THREE.Vector2() },
      uFarProj: this.farProj,
      uRocketDust: { value: 0 },
    };

    // Rings that spread out with distance, so near and far ground both get
    // the detail they need from one mesh.
    const mesh = (r0: number, r1: number, rings: number, spokes: number, isFar: boolean) => {
      const pos = new Float32Array((rings + 1) * (spokes + 1) * 3);
      const idx: number[] = [];
      let k = 0;
      for (let i = 0; i <= rings; i++) {
        const t = i / rings;
        const r = r0 === 0 && i === 0 ? 0 : Math.max(r0, 1) * Math.pow(r1 / Math.max(r0, 1), t);
        for (let j = 0; j <= spokes; j++) {
          const a = (j / spokes) * Math.PI * 2;
          pos[k++] = Math.cos(a) * r;
          pos[k++] = 0;
          pos[k++] = Math.sin(a) * r;
          if (i < rings && j < spokes) {
            const p = i * (spokes + 1) + j;
            idx.push(p, p + 1, p + spokes + 1, p + 1, p + spokes + 2, p + spokes + 1);
          }
        }
      }
      const g = new THREE.BufferGeometry();
      g.setAttribute("position", new THREE.BufferAttribute(pos, 3));
      g.setAttribute("normal", new THREE.BufferAttribute(new Float32Array(pos.length).map((_, i) => (i % 3 === 1 ? 1 : 0)), 3));
      g.setIndex(idx);
      const m = new THREE.Mesh(g, this.material(isFar, gfx.groundLayers));
      m.frustumCulled = false;
      m.receiveShadow = !isFar;
      return m;
    };
    this.far = mesh(200, REACH * 0.985, gfx.terrain[0], gfx.terrain[1], true);
    this.far.renderOrder = -90;
    this.near = mesh(0, 3000, 40, 96, false);
    this.near.renderOrder = -60;
    // The far country has its own depth range. Clear it before anything near
    // the rocket is drawn, so both keep full depth precision.
    const wipe = new THREE.Mesh(new THREE.PlaneGeometry(0, 0), new THREE.MeshBasicMaterial());
    wipe.frustumCulled = false;
    wipe.renderOrder = -70;
    wipe.onBeforeRender = (r) => {
      r.state.buffers.depth.setMask(true);
      r.clearDepth();
    };
    this.group.add(this.far, wipe, this.near);
    this.far.onBeforeRender = (_r, _s, cam) => {
      const c = cam as THREE.PerspectiveCamera;
      this.uniforms.uSoft.value = Math.max(0, Math.log2(14 / c.fov));
      this.farProj.value.copy(c.projectionMatrix);
      const [n0, f0] = [40, 160000];
      this.farProj.value.elements[10] = -(f0 + n0) / (f0 - n0);
      this.farProj.value.elements[14] = (-2 * f0 * n0) / (f0 - n0);
    };
  }

  private material(far: boolean, layers: number): THREE.MeshStandardMaterial {
    const m = new THREE.MeshStandardMaterial({ color: "#ffffff", roughness: 0.96, metalness: 0, envMapIntensity: 1 });
    m.defines = { ...m.defines, ...(far ? { FAR_LAND: 1 } : {}), LAYERS: layers };
    m.customProgramCacheKey = () => `land${far}${layers}`;
    m.onBeforeCompile = (s) => {
      Object.assign(s.uniforms, this.uniforms);
      s.vertexShader = s.vertexShader
        .replace("#include <common>", `#include <common>\nvarying vec3 vW; uniform sampler2D uMap; uniform mat4 uFarProj;`)
        .replace(
          "#include <begin_vertex>",
          `vec3 transformed = position; vec2 mapUv = position.xz/${(REACH * 2).toFixed(1)}+0.5;
           #ifdef FAR_LAND
             transformed.y = texture2D(uMap,mapUv).r*(1.0-smoothstep(0.58,0.88,length(position.xz)/${REACH.toFixed(1)})) - dot(position.xz,position.xz)/12742000.0-0.02;
           #endif
           vW = transformed;`,
        )
        .replace("#include <project_vertex>", `#include <project_vertex>
           #ifdef FAR_LAND
             gl_Position = uFarProj*mvPosition;
           #endif`);
      s.fragmentShader = s.fragmentShader
        .replace(
          "#include <common>",
          `#include <common>
           varying vec3 vW; uniform sampler2D uMap; uniform sampler2D uSite; uniform sampler2D uDetail; uniform sampler2D uWorn; uniform float uSoft; uniform vec2 uDrift; uniform float uRocketDust; uniform float uTime; uniform vec2 uWind;
           ${NOISE} ${SKY_LOOKUP} ${AERIAL} ${COVER}
           vec3 gBump; float gRough;`,
        )
        .replace(
          "#include <color_fragment>",
          `
          vec2 P = vW.xz; float R = length(P); vec4 land = texture2D(uMap,P/${(REACH * 2).toFixed(1)}+0.5);
          vec3 slopeN = normalize(vec3(-land.g,1.0,-land.b)); float steep = 1.0-slopeN.y; float high = land.r;
          // Lake bed close up: two turned copies of the surface, mixed so no repeat shows.
          vec2 u1 = P/5.6; vec4 d1 = texture2D(uDetail,u1);
          vec4 det = d1;
          #if LAYERS > 1
            vec2 u2 = mat2(0.788,0.616,-0.616,0.788)*P/8.9+0.37; vec4 d2 = texture2D(uDetail,u2);
            float mixer = smoothstep(0.38,0.62,vnoise(P*0.11)+0.25*(vnoise(P*0.9)-0.5)); det = mix(d1,d2,mixer);
          #endif
          vec2 nb = det.xy*2.0-1.0;
          // Closer than a few metres, finer grain of the same clay.
          float close = smoothstep(9.0,1.5,distance(cameraPosition,vW)); vec4 fineD = texture2D(uDetail,mat2(0.6,0.8,-0.8,0.6)*P/0.83); nb += (fineD.xy*2.0-1.0)*0.42*close; det.b *= mix(1.0,fineD.b*2.0,0.6*close); float fadeD = smoothstep(260.0,30.0,distance(cameraPosition,vW));
          float tone = fbm(P*0.0045,5), patches = fbm(P*0.03+3.0,4), streak = fbm(vec2(dot(P,vec2(0.9,0.43))*0.004,dot(P,vec2(-0.43,0.9))*0.035),4);
          vec3 playa = mix(vec3(0.545,0.468,0.362),vec3(0.650,0.580,0.470),clamp(tone*1.25-0.12,0.0,1.0));
          playa *= 0.90+0.20*patches; playa = mix(playa,playa*vec3(0.86,0.85,0.86),smoothstep(0.52,0.78,streak)*0.55);
          playa *= mix(1.0,det.b*2.0,0.35+0.65*fadeD);
          vec4 marks = texture2D(uSite,P/128.0+0.5)*step(max(abs(P.x),abs(P.y)),64.0);
          playa *= 1.0-marks.r*0.17-marks.g*0.16; playa = mix(playa,vec3(0.62,0.54,0.42),marks.b*0.22);
          // Range markings: a faint ring every 100 m.
          float dr = abs(mod(R+50.0,100.0)-50.0); float ring = (1.0-smoothstep(0.0,max(fwidth(R)*1.3,0.12),dr))*step(60.0,R)*step(R,1050.0)*smoothstep(3.0,0.6,fwidth(R));
          playa = mix(playa,vec3(0.86,0.84,0.80),ring*0.30);
          vec3 col = playa; gRough = 0.97-0.05*(det.a-0.5);
          gBump = vec3(nb.x,0.0,nb.y)*(0.55*fadeD)*(1.0-marks.r*0.45);
          gBump.xz += (vec2(vnoise(P*3.0+1.7),vnoise(P*3.0+9.1))-0.5)*0.55*(marks.g+marks.b*0.35);
          // From the air: silt sheets and stains across the bed.
          col *= 0.86+0.28*smoothstep(0.30,0.70,fbm(P*0.0013+20.0,5));
          float aloft = smoothstep(60.0,500.0,distance(cameraPosition,vW));
          col *= mix(1.0,texture2D(uDetail,mat2(0.8,0.6,-0.6,0.8)*P/420.0).b*2.0,0.55*aloft)*mix(1.0,texture2D(uDetail,P/97.0+0.21).b*2.0,0.45*aloft);
          #ifdef FAR_LAND
            // Gravel fans, banded rock and scree on the ranges, scrub in the washes.
            float rn = fbm(P*0.0016,5), fine = fbm(P*0.011,4);
            vec4 w1 = texture2D(uWorn,mat2(0.94,0.34,-0.34,0.94)*P/3700.0,uSoft), w2 = texture2D(uWorn,mat2(0.77,-0.64,0.64,0.77)*P/1130.0+0.3,uSoft);
            vec2 wornS = mat2(0.94,-0.34,0.34,0.94)*(w1.xy*2.0-1.0)*1.0+mat2(0.77,0.64,-0.64,0.77)*(w2.xy*2.0-1.0)*0.45; float dip = (w1.b-0.5)*0.75+(w2.b-0.5)*0.45;
            float strata = 0.5+0.5*sin((high*0.034+rn*7.0+fine*1.6));
            // Washes that braid down the fans, pale with fresh silt.
            float wash = 1.0-smoothstep(0.0,0.06,abs(fbm(P*0.0021+(fbm(P*0.0006,3)-0.5)*3.0,5)-0.47));
            vec3 fan = mix(vec3(0.270,0.205,0.142),vec3(0.375,0.295,0.212),fine); fan = mix(fan,vec3(0.50,0.43,0.33),wash*0.55);
            vec3 rock = mix(vec3(0.150,0.104,0.078),vec3(0.300,0.215,0.155),clamp(strata*0.55+fine*0.5,0.0,1.0));
            rock = mix(rock,vec3(0.285,0.240,0.205),smoothstep(0.5,0.8,rn)*0.6);
            vec3 scrub = vec3(0.118,0.122,0.074);
            float onHill = smoothstep(6.0,70.0,high); float rocky = smoothstep(0.035,0.20,steep+fine*0.05+w1.a*0.05-0.035);
            vec3 hill = mix(fan,rock,rocky); hill = mix(hill,scrub,(1.0-rocky)*smoothstep(0.42,0.66,fbm(P*0.0045+5.0,4))*0.62);
            hill *= 1.18-0.42*smoothstep(0.42,0.95,land.a); hill *= clamp(1.0-dip*(0.5+0.5*rocky),0.45,1.35); hill = mix(hill,vec3(0.44,0.375,0.285),smoothstep(0.16,0.42,dip)*(1.0-rocky)*0.5);
            // Old shorelines and damp ground round the edge of the lake bed.
            float bank = smoothstep(2300.0,4300.0,R+1500.0*(fbm(P*0.0004,4)-0.5));
            col = mix(col,col*vec3(0.70,0.67,0.62),bank*(0.45+0.55*smoothstep(0.35,0.65,fbm(P*0.0012+8.0,5))));
            col = mix(col,hill,onHill);
            gBump += vec3(land.g,0.0,land.b)*-1.0-vec3(wornS.x,0.0,wornS.y)*(0.16+0.55*rocky+0.25*smoothstep(0.0,0.05,steep))*onHill;
          #endif
          diffuseColor.rgb = col;`,
        )
        .replace("#include <roughnessmap_fragment>", "float roughnessFactor = gRough;")
        .replace(
          "#include <normal_fragment_begin>",
          `vec3 wn = normalize(vec3(0.0,1.0,0.0)+gBump); vec3 normal = normalize((viewMatrix*vec4(wn,0.0)).xyz); vec3 nonPerturbedNormal = normal;`,
        )
        .replace("#include <normal_fragment_maps>", "")
        .replace(
          "#include <opaque_fragment>",
          `float shade = 1.0-0.62*cloudCover(vW.xz-uSunDir.xz/max(uSunDir.y,0.15)*(2900.0-vW.y),uDrift)*step(0.02,uSunDir.y);
           outgoingLight *= mix(1.0,shade,0.85);
           outgoingLight = aerial(outgoingLight,vW,cameraPosition);
           #ifdef FAR_LAND
             // Past the edge of the map the ground melts into the haze.
             float edge = smoothstep(0.72,0.97,R/${REACH.toFixed(1)}); outgoingLight = mix(outgoingLight,skyView(normalize(vW-cameraPosition)),edge);
           #endif
           #include <opaque_fragment>`,
        )
        .replace("#include <tonemapping_fragment>", "")
        .replace("#include <fog_fragment>", "");
    };
    return m;
  }

  dispose() {
    this.map.dispose();
    this.site.dispose();
    this.worn.dispose();
    for (const m of [this.far, this.near]) {
      m.geometry.dispose();
      (m.material as THREE.Material).dispose();
    }
  }
}
