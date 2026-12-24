import * as THREE from "three";
import { AERIAL, NOISE, SKY_LOOKUP } from "./glsl";
import { pass, type DetailMaps } from "./bake";
import { drawHillShade, drawMap, INNER, landPictures, REACH } from "./land";
import { noise3 } from "./noise3";
import type { Gfx } from "./quality";
import { CANOPIES, CARS, LINE } from "./site";
import type { AirUniforms } from "./sky";
import { TRAIL, TRAIL_SHADE, trailUniforms } from "./trail";

/** Fair-weather cumulus: flat base and highest top, m above the pad. */
export const CLOUD_BASE = 1150;
export const CLOUD_TOP = 1950;

/** Cloud cover (0..1) over a place, shared by the clouds and their shadows on the ground. Metres. */
export const COVER = /* glsl */ `
uniform highp sampler3D uNoise;
uniform float uCover;
float cloudCover(vec2 p, vec2 drift){
  vec2 q = p+drift; float a = textureLod(uNoise,vec3(q*0.000085+vec2(0.025,0.475),0.31),0.0).r, b = textureLod(uNoise,vec3(q*0.00031+vec2(0.30,0.60),0.77),0.0).a;
  float c = smoothstep(0.905-uCover,1.15-uCover,a*0.70+b*0.34);
  // Launches wait for clear sky overhead.
  return c*smoothstep(0.06,0.42,c)*smoothstep(500.0,1500.0,length(p)); }
`;

/** The country round the pad: a dry lake bed ringed by worn desert ranges, from real elevation and satellite pictures. */
export class Terrain {
  readonly group = new THREE.Group();
  private map: THREE.WebGLRenderTarget;
  private far: THREE.Mesh;
  private near: THREE.Mesh;
  private farProj = { value: new THREE.Matrix4() };
  readonly cover = { value: 0.37 };
  /** Marks the launch crew left round the pad. */
  private site: THREE.WebGLRenderTarget;
  /** The hills' own shadows, for the sun where it stands now. */
  private shade: THREE.WebGLRenderTarget;
  private sunDir = new THREE.Vector3(0, 1, 0);
  private drawn = false;
  private readonly parked = [...CARS, ...CANOPIES];
  private gone = false;
  /** Called once the land has been drawn from its pictures. */
  onReady: (() => void) | null = null;
  /** Gullies and spurs finer than the map holds: slope, hollows and height, repeating. */
  private worn: THREE.WebGLRenderTarget;
  readonly uniforms: Record<string, THREE.IUniform>;

  constructor(private renderer: THREE.WebGLRenderer, air: AirUniforms, details: DetailMaps, gfx: Gfx) {
    const n = gfx.tier === "low" ? 1024 : 2048;
    this.map = new THREE.WebGLRenderTarget(n, n, { type: THREE.HalfFloatType, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false });
    this.shade = new THREE.WebGLRenderTarget(1024, 1024, { minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false });
    landPictures().ready(() => {
      if (this.gone) return;
      drawMap(renderer, this.map);
      this.drawn = true;
      this.sunAt(this.sunDir);
      this.onReady?.();
    });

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
      ...trailUniforms,
      uMap: { value: this.map.texture },
      uShade: { value: this.shade.texture },
      uWide: { value: landPictures().wide },
      uInner: { value: landPictures().near },
      uNoise: { value: noise3(renderer) },
      /** Range rings every 100 m, for the recovery map. */
      uRings: { value: 0 },
      /** What stands on the flight line, for its shadows: x, z, turn, and 1 for a canopy. */
      uParked: { value: this.parked.map(([x, z, a], i) => new THREE.Vector4(x, z, a, i < CARS.length ? 0 : 1)) },
      uLine: { value: LINE.clone() },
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
    this.far = mesh(2850, REACH * 0.985, gfx.terrain[0], gfx.terrain[1], true);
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

  /** The flight line has been turned about the pad: move its shadows with it. */
  turnLine(by: number) {
    const [c, s] = [Math.cos(by), Math.sin(by)];
    const turn = (x: number, z: number) => [c * x + s * z, c * z - s * x] as const;
    this.parked.forEach(([x, z, a], i) => {
      const v = (this.uniforms.uParked.value as THREE.Vector4[])[i];
      [v.x, v.y] = turn(x, z);
      v.z = a + by;
    });
    (this.uniforms.uLine.value as THREE.Vector2).set(...turn(LINE.x, LINE.y));
  }

  /** The sun has moved: let the hills throw their shadows its way. */
  sunAt(dir: THREE.Vector3) {
    this.sunDir.copy(dir);
    if (this.drawn) drawHillShade(this.renderer, this.shade, this.map.texture, dir);
  }

  private material(far: boolean, layers: number): THREE.MeshStandardMaterial {
    const m = new THREE.MeshStandardMaterial({ color: "#ffffff", roughness: 0.96, metalness: 0, envMapIntensity: 1 });
    m.defines = { ...m.defines, ...(far ? { FAR_LAND: 1 } : {}), LAYERS: layers, PARKED: this.parked.length };
    m.customProgramCacheKey = () => `land${far}${layers}`;
    m.onBeforeCompile = (s) => {
      Object.assign(s.uniforms, this.uniforms);
      s.vertexShader = s.vertexShader
        .replace("#include <common>", `#include <common>\nvarying vec3 vW; uniform sampler2D uMap; uniform mat4 uFarProj;`)
        .replace(
          "#include <begin_vertex>",
          `vec3 transformed = position; vec2 mapUv = position.xz/${(REACH * 2).toFixed(1)}+0.5;
           #ifdef FAR_LAND
             transformed.y = texture2D(uMap,mapUv).r*(1.0-smoothstep(0.70,0.97,length(position.xz)/${REACH.toFixed(1)})) - dot(position.xz,position.xz)/12742000.0-0.02;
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
           varying vec3 vW; uniform sampler2D uMap; uniform sampler2D uShade; uniform sampler2D uWide; uniform sampler2D uInner; uniform float uRings; uniform sampler2D uSite; uniform sampler2D uDetail; uniform sampler2D uWorn; uniform float uSoft; uniform vec2 uDrift; uniform float uRocketDust; uniform float uTime; uniform vec2 uWind;
           ${NOISE} ${SKY_LOOKUP} ${AERIAL} ${COVER} ${TRAIL} ${TRAIL_SHADE}
           vec3 gBump; float gRough;
           uniform vec4 uParked[PARKED]; uniform vec2 uLine;
           float boxShade(vec3 o, vec3 d, vec3 h, float soft){ vec3 m = 1.0/d, k = abs(m)*h, a = -m*o-k, b = -m*o+k; return smoothstep(0.0,soft,min(min(b.x,b.y),b.z)-max(max(a.x,a.y),a.z)); }
           // Shadows of the cars and canopies, too far off for the rocket's shadow map.
           float lineShade(vec2 p, float px){ float s = 0.0; if (length(p-uLine) > 75.0 || uSunDir.y < 0.03) return 1.0;
             for (int i = 0; i < PARKED; i++) { vec4 q = uParked[i]; float c = cos(q.z), n = sin(q.z); vec2 r = p-q.xy; vec3 o = vec3(c*r.x-n*r.y,0.0,n*r.x+c*r.y), d = normalize(vec3(c*uSunDir.x-n*uSunDir.z,uSunDir.y,n*uSunDir.x+c*uSunDir.z)); float soft = 0.15+px*1.5;
               if (q.w > 0.5) s = max(s,boxShade(o-vec3(0.0,2.35,0.0),d,vec3(1.5,0.25,1.5),soft)); else { s = max(s,boxShade(o-vec3(0.0,0.62,0.0),d,vec3(0.92,0.5,2.3),soft)); s = max(s,boxShade(o-vec3(0.0,1.45,-0.3),d,vec3(0.78,0.36,0.95),soft)); } }
             return 1.0-s; }
           float billow(vec2 p, float z){ return textureLod(uNoise,vec3(p,z),0.0).r; }
           // Wheel tracks across the bed, from years of trucks going out to look for rockets.
           float tracks(vec2 p, float px){ float s = 0.0; for (int i = 0; i < 9; i++) { float k = float(i), a = k*2.399+0.35, c = cos(a), n = sin(a); vec2 q = vec2(p.x*c+p.y*n,p.y*c-p.x*n);
             float y = q.y-(h11(k*7.3+0.2)-0.5)*260.0-34.0*sin(q.x*0.006+k*1.7)-7.0*sin(q.x*0.021+k); float w = 0.16+px*0.7, A = min(1.0,0.16/w); float r = exp(-pow((abs(y)-0.82)/w,2.0)); s += r*A*(0.45+0.55*h11(k+3.0))*smoothstep(1500.0,500.0,abs(q.x)); } return min(1.0,s); }`,
        )
        .replace(
          "#include <color_fragment>",
          `
          vec2 P = vW.xz; float R = length(P); vec4 land = texture2D(uMap,P/${(REACH * 2).toFixed(1)}+0.5);
          vec3 slopeN = normalize(vec3(-land.g,1.0,-land.b)); float steep = 1.0-slopeN.y; float high = land.r;
          // Lake bed close up: two turned copies of the surface, mixed so no repeat shows.
          vec2 u1 = P/3.4; vec4 d1 = texture2D(uDetail,u1);
          vec4 det = d1;
          #if LAYERS > 1
            vec2 u2 = mat2(0.788,0.616,-0.616,0.788)*P/5.3+0.37; vec4 d2 = texture2D(uDetail,u2);
            float mixer = smoothstep(0.38,0.62,vnoise(P*0.11)+0.25*(vnoise(P*0.9)-0.5)); det = mix(d1,d2,mixer);
          #endif
          vec2 nb = det.xy*2.0-1.0;
          // Closer than a few metres, finer grain of the same clay.
          float close = smoothstep(9.0,1.5,distance(cameraPosition,vW)); vec4 fineD = texture2D(uDetail,mat2(0.6,0.8,-0.8,0.6)*P/0.83); nb += (fineD.xy*2.0-1.0)*0.42*close; det.b *= mix(1.0,fineD.b*2.0,0.6*close); float fadeD = smoothstep(260.0,30.0,distance(cameraPosition,vW));
          // Colour from orbit: 10 m to a dot over the lake bed, 33 m beyond.
          vec2 inUv = P/${(INNER * 2).toFixed(1)}+0.5; float inner = smoothstep(${(INNER * 0.96).toFixed(1)},${(INNER * 0.8).toFixed(1)},max(abs(P.x),abs(P.y)));
          vec3 orbit = texture2D(uWide,P/${(REACH * 2).toFixed(1)}+0.5).rgb; orbit = mix(orbit,texture2D(uInner,inUv).rgb,inner);
          float px = length(fwidth(P));
          // What lies between the picture's dots and the surface underfoot: silt sheets, damp streaks, crust.
          float tone = billow(P*0.00052+0.31,0.13), patches = billow(P*0.0022+tone*0.7,0.41), streak = billow(vec2(P.x*0.00028,P.y*0.00105)+tone*0.35,0.67), crust = mix(0.5,billow(P*0.0125,0.89),smoothstep(12.0,3.0,px));
          orbit = mix(orbit,vec3(dot(orbit,vec3(0.3,0.6,0.1))),0.20);
          vec3 playa = orbit*vec3(0.60,0.595,0.67)*(0.76+0.30*tone+0.20*patches); playa *= mix(vec3(1.0),vec3(0.80,0.83,0.88),smoothstep(0.50,0.68,streak)*0.7); playa *= 0.94+0.12*crust;
          playa *= mix(1.0,det.b*2.0,0.35+0.65*fadeD);
          if (R < 1700.0) playa *= 1.0-0.40*tracks(P,px);
          vec4 marks = texture2D(uSite,P/128.0+0.5)*step(max(abs(P.x),abs(P.y)),64.0);
          playa *= 1.0-marks.r*0.17-marks.g*0.16; playa = mix(playa,vec3(0.62,0.54,0.42),marks.b*0.22);
          // Range markings: a faint ring every 100 m.
          float dr = abs(mod(R+50.0,100.0)-50.0); float ring = (1.0-smoothstep(0.0,max(fwidth(R)*1.3,0.12),dr))*step(60.0,R)*step(R,1050.0)*smoothstep(3.0,0.6,fwidth(R))*uRings;
          playa = mix(playa,vec3(0.86,0.84,0.80),ring*0.30);
          vec3 col = playa; gRough = 0.97-0.05*(det.a-0.5);
          gBump = vec3(nb.x,0.0,nb.y)*(0.55*fadeD)*(1.0-marks.r*0.45);
          gBump.xz += (vec2(vnoise(P*3.0+1.7),vnoise(P*3.0+9.1))-0.5)*0.55*(marks.g+marks.b*0.35);
          float aloft = smoothstep(60.0,500.0,distance(cameraPosition,vW));
          col *= mix(1.0,0.84+0.24*billow(vec2(P.x*0.0009,P.y*0.0034)+tone*0.5,0.29)+0.08*billow(P*0.017+tone*0.6,0.53),aloft);
          #ifdef FAR_LAND
            // The hills: colour from orbit, with gullies and scree finer than it shows.
            float fine = billow(P*0.0027,0.23);
            vec4 w1 = texture2D(uWorn,mat2(0.94,0.34,-0.34,0.94)*P/3700.0,uSoft), w2 = texture2D(uWorn,mat2(0.77,-0.64,0.64,0.77)*P/1130.0+0.3,uSoft);
            vec2 wornS = mat2(0.94,-0.34,0.34,0.94)*(w1.xy*2.0-1.0)+mat2(0.77,0.64,-0.64,0.77)*(w2.xy*2.0-1.0)*0.45; float dip = (w1.b-0.5)*0.75+(w2.b-0.5)*0.45;
            float onHill = smoothstep(4.0,50.0,high); float rocky = smoothstep(0.02,0.16,steep+w1.a*0.05-0.035);
            vec3 hill = orbit*(0.80+0.40*fine)*clamp(1.0-dip*(0.35+0.4*rocky),0.5,1.3); hill *= 1.12-0.30*smoothstep(0.42,0.95,land.a);
            col = mix(col,hill,onHill);
            gBump += vec3(land.g,0.0,land.b)*-1.0-vec3(wornS.x,0.0,wornS.y)*(0.12+0.42*rocky)*onHill;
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
          `// Shadows of the clouds and the hills take the sun away but leave the sky's light.
           float low = max(uSunDir.y,0.09); float cs = cloudCover(vW.xz+uSunDir.xz/low*(${(CLOUD_BASE + 200).toFixed(1)}-vW.y),uDrift);
           float sunny = (1.0-0.86*smoothstep(0.22,0.62,cs)*step(0.02,uSunDir.y)*smoothstep(260.0,900.0,R))*texture2D(uShade,P/${(REACH * 2).toFixed(1)}+0.5).r;
           if (R < 12000.0) sunny *= trailShade(vW,uSunDir);
           sunny *= lineShade(P,length(fwidth(P)));
           outgoingLight -= reflectedLight.directDiffuse*(1.0-sunny);
           // Clay looks brighter towards the sun than away from it.
           outgoingLight *= 1.0+0.45*pow(max(0.0,dot(normalize(vW-cameraPosition),uSunDir)),3.0);
           outgoingLight = aerial(outgoingLight,vW,cameraPosition);
           #ifdef FAR_LAND
             // Past the edge of the map the ground melts into the haze.
             float edge = smoothstep(0.76,0.97,R/${REACH.toFixed(1)}); outgoingLight = mix(outgoingLight,skyView(normalize(vW-cameraPosition)),edge);
           #endif
           #include <opaque_fragment>`,
        )
        .replace("#include <tonemapping_fragment>", "")
        .replace("#include <fog_fragment>", "");
    };
    return m;
  }

  dispose() {
    this.gone = true;
    this.map.dispose();
    this.shade.dispose();
    this.site.dispose();
    this.worn.dispose();
    for (const m of [this.far, this.near]) {
      m.geometry.dispose();
      (m.material as THREE.Material).dispose();
    }
  }
}
