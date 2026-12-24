import * as THREE from "three";
import type { DetailMaps, Detail } from "./bake";
import type { GeoPart } from "../types";
import type { Livery } from "./livery";
import { HEAT, sample, STRESS, type Ramp } from "../ramps";

/** How a part's surface looks: base material, plus a fine detail map. */
export interface Look extends THREE.MeshPhysicalMaterialParameters {
  detail: Detail;
  /** Size of one repeat of the detail map, m (round the part, along it). */
  tile: [number, number];
  /** Depth of the bumps, and how far the map changes colour and roughness. */
  bump: number;
  tint: number;
  vary: number;
}

const look = (detail: Detail, tile: number | [number, number], bump: number, tint: number, vary: number, m: THREE.MeshPhysicalMaterialParameters): Look => ({
  detail, tile: typeof tile === "number" ? [tile, tile] : tile, bump, tint, vary, ...m,
});

export const LOOKS = {
  aluminium: look("metal", [0.12, 0.05], 0.5, 1, 1, { color: "#d2d4d6", metalness: 1, roughness: 0.3 }),
  steel: look("metal", [0.12, 0.05], 0.45, 1, 1, { color: "#b4b6b8", metalness: 1, roughness: 0.34 }),
  zinc: look("metal", 0.05, 0.5, 1, 1, { color: "#cfc9b6", metalness: 1, roughness: 0.38 }),
  brass: look("metal", 0.05, 0.4, 1, 1, { color: "#d6b06a", metalness: 1, roughness: 0.3 }),
  carbon: look("twill", 0.064, 0.55, 1, 1, { color: "#2b2d30", metalness: 0, roughness: 0.42, clearcoat: 1, clearcoatRoughness: 0.06 }),
  glassTube: look("wound", 0.052, 0.4, 1, 0.8, { color: "#d8cfa9", roughness: 0.4, clearcoat: 0.8, clearcoatRoughness: 0.14 }),
  glassSheet: look("weave", 0.06, 0.45, 1, 0.8, { color: "#ccd0a4", roughness: 0.42, clearcoat: 0.65, clearcoatRoughness: 0.2 }),
  gelcoat: look("paint", 0.09, 0.5, 1, 0.9, { color: "#e9e7e0", roughness: 0.38, clearcoat: 0.9, clearcoatRoughness: 0.1 }),
  phenolic: look("kraft", [0.1, 0.1], 0.35, 1, 0.8, { color: "#744a2b", roughness: 0.52, clearcoat: 0.35, clearcoatRoughness: 0.35 }),
  kraft: look("kraft", [0.12, 0.12], 0.8, 1, 0.5, { color: "#c39c69", roughness: 0.84 }),
  wood: look("ply", [0.09, 0.14], 0.6, 1, 0.5, { color: "#d8b27e", roughness: 0.72 }),
  plastic: look("paint", 0.06, 0.6, 1, 0.8, { color: "#e4e5e4", roughness: 0.46, clearcoat: 0.25, clearcoatRoughness: 0.35 }),
  black: look("paint", 0.04, 0.6, 1, 0.8, { color: "#1b1c1e", roughness: 0.5 }),
  printed: look("printed", 0.025, 0.8, 1, 0.6, { color: "#e6e2d6", roughness: 0.58 }),
  nylon: look("nylon", 0.04, 0.6, 1, 0.3, { color: "#d9531e", roughness: 0.78, sheen: 0.6, sheenRoughness: 0.5, sheenColor: new THREE.Color("#ff9a6a") }),
  nomex: look("nylon", 0.09, 1.1, 1, 0.3, { color: "#dba23c", roughness: 0.9, sheen: 0.5, sheenRoughness: 0.7, sheenColor: new THREE.Color("#ffd89a") }),
  kevlar: look("cord", 0.012, 1.1, 1, 0.3, { color: "#d9b43e", roughness: 0.72, sheen: 0.4, sheenColor: new THREE.Color("#fff0a8") }),
  cord: look("cord", 0.012, 1.1, 1, 0.3, { color: "#23262b", roughness: 0.8 }),
  anodised: look("metal", [0.1, 0.05], 0.3, 1, 0.9, { color: "#2a2c30", metalness: 0.92, roughness: 0.38 }),
  graphite: look("metal", 0.03, 0.5, 1, 0.8, { color: "#2c2b2a", metalness: 0.35, roughness: 0.62 }),
  board: look("weave", 0.02, 0.3, 1, 0.5, { color: "#17603a", roughness: 0.42, clearcoat: 0.7, clearcoatRoughness: 0.2 }),
} satisfies Record<string, Look>;

/** The look of a part, from its material's library id or name. */
export function lookFor(p: GeoPart): Look {
  const key = `${p.library_id ?? ""} ${p.material ?? ""}`.toLowerCase();
  if (p.shape === "recovery") return p.kind === "streamer" ? { ...LOOKS.nylon, color: "#dfc93a" } : LOOKS.nylon;
  if (/brass/.test(key)) return LOOKS.brass;
  if (/al-|alumin/.test(key)) return LOOKS.aluminium;
  if (/steel|titan|metal/.test(key)) return LOOKS.steel;
  if (/carbon/.test(key)) return LOOKS.carbon;
  if (/glass|g10|g12|fr4|fw251|fibre|fiber/.test(key)) return p.shape === "fins" || p.shape === "ring" ? LOOKS.glassSheet : p.kind === "nosecone" || p.kind === "transition" ? LOOKS.gelcoat : LOOKS.glassTube;
  if (/phenolic/.test(key)) return LOOKS.phenolic;
  if (/paper|card|kraft|quantum|blue ?tube/.test(key)) return LOOKS.kraft;
  if (/balsa|ply|wood|birch|spruce|mdf|pine/.test(key)) return LOOKS.wood;
  if (/pla|petg|abs|print/.test(key)) return LOOKS.printed;
  if (/nylon|ripstop/.test(key) && p.shape !== "railbutton") return LOOKS.nylon;
  if (/kevlar|aramid/.test(key)) return LOOKS.kevlar;
  if (/acetal|delrin/.test(key)) return LOOKS.black;
  return LOOKS.plastic;
}

/** The designer's paint: sprayed colour over primer, buffed to the shine they chose. */
export function paintOver(p: GeoPart, base: Look): Look {
  const a = p.appearance;
  if (!a) return base;
  const [r, g, b, al] = a.paint;
  return {
    ...LOOKS.gelcoat,
    color: new THREE.Color(`rgb(${r},${g},${b})`),
    roughness: 0.78 - 0.5 * a.shine,
    clearcoat: Math.min(1, a.shine * 1.2),
    clearcoatRoughness: 0.28 - 0.22 * a.shine,
    ...(al < 255 ? { transparent: true, opacity: al / 255 } : {}),
  };
}

// ---------- result colours ----------

const ramps = new Map<Ramp, THREE.DataTexture>();
/** A colour ramp as a texture, in linear light. */
export function rampTexture(r: Ramp): THREE.DataTexture {
  let t = ramps.get(r);
  if (!t) {
    const n = 256;
    const d = new Uint16Array(n * 4);
    const c = new THREE.Color();
    for (let i = 0; i < n; i++) {
      sample(r, i / (n - 1), c);
      d[i * 4] = THREE.DataUtils.toHalfFloat(c.r);
      d[i * 4 + 1] = THREE.DataUtils.toHalfFloat(c.g);
      d[i * 4 + 2] = THREE.DataUtils.toHalfFloat(c.b);
      d[i * 4 + 3] = THREE.DataUtils.toHalfFloat(1);
    }
    t = new THREE.DataTexture(d, n, 1, THREE.RGBAFormat, THREE.HalfFloatType);
    t.minFilter = t.magFilter = THREE.LinearFilter;
    t.needsUpdate = true;
    ramps.set(r, t);
  }
  return t;
}

/** Value that marks a point with no result. */
export const NO_VALUE = -1e30;

/** Settings every part's material shares: which result is shown, and how. */
export class ResultStyle {
  readonly uniforms = {
    /** 0 real surface, 1 result colours; in between while switching. */
    uData: { value: 0 },
    uRange: { value: new THREE.Vector2(0, 1) },
    /** Logarithmic scale. */
    uLog: { value: 0 },
    uRamp: { value: rampTexture(HEAT) as THREE.Texture },
    /** Number of flat colour bands, or 0 for a smooth scale. */
    uBands: { value: 0 },
    uIso: { value: 0 },
    uMesh: { value: 0 },
    /** Deflected shape: sideways shift (r) and slope (g) along the rocket, already magnified. */
    uDefl: { value: null as THREE.Texture | null },
    uDeflOn: { value: 0 },
    /** The sheltered side: the wind meets the rocket on +x. */
    uDeflDir: { value: new THREE.Vector3(-1, 0, 0) },
    uLen: { value: 1 },
    /** Turns the light falling on a white surface into display brightness (1 in full sun). */
    uLight: { value: 0.4 },
    /** Which way round the paint's lettering faces, rad. */
    uTurn: { value: 0 },
    /** How strongly light and shade shape the result colours: 1 in flight, gentler where the colours are read closely. */
    uRelief: { value: 0.6 },
  };
  ramp(r: Ramp) {
    this.uniforms.uRamp.value = rampTexture(r);
  }
}
void STRESS;

/** The painted airframe: the livery wrapped round the body, black fins with bright tips, bare carbon by the motor. */
const PAINT = `
         uniform sampler2D uLivery; uniform sampler2D uTwill; uniform vec2 uLiv; uniform float uTurn;
         vec3 paint(inout vec4 det){
           float back = (1.0-vAlong)*uLen; vec3 weave = vec3(0.034,0.035,0.038);
           if (uRound < 0.5) { float rr = length(vBody.xz), w = max(fwidth(rr),1e-5); return mix(weave*0.55,vec3(0.80,0.069,0.0070),smoothstep(-w,w,rr-uLiv.y)); }
           float a = atan(vBody.z,vBody.x)*0.15915494-uTurn*0.15915494, a1 = fract(a), a2 = fract(a+0.5)-0.5, s = 1.0-vAlong;
           vec2 dx = vec2(dFdx(s),dFdx(a1)), dy = vec2(dFdy(s),dFdy(a1)); float ax = dFdx(a2), ay = dFdy(a2);
           if (abs(ax)+abs(ay) < abs(dx.y)+abs(dy.y)) { dx.y = ax; dy.y = ay; }
           vec3 c = textureGrad(uLivery,vec2(s,a),dx,dy).rgb;
           if (back > uLiv.x) { det = texture2D(uTwill,vM/vec2(0.05)); c = weave; }
           return c; }`;

export interface PartUniforms {
  uDetail: THREE.IUniform<THREE.Texture | null>;
  uTile: THREE.IUniform<THREE.Vector2>;
  uAmt: THREE.IUniform<THREE.Vector3>;
  /** Verdict colour for the whole part; w = 1 uses it instead of the ramp. */
  uFlat: THREE.IUniform<THREE.Vector4>;
  /** 1 solid to 0 gone, as a fine dissolve. */
  uFade: THREE.IUniform<number>;
  uToRocket: THREE.IUniform<THREE.Matrix4>;
  /** 1 for round parts, 0 for flat ones, which get no strip of light. */
  uRound: THREE.IUniform<number>;
  /** Magnified deflection of a fin's tip, m. */
  uFinDefl: THREE.IUniform<number>;
}

/**
 * One material for both views of a part: its real surface, and any result
 * painted on it. Switching blends from one to the other, so nothing about
 * the scene (time, camera, selection) has to change.
 */
export function partMaterial(l: Look, details: DetailMaps, style: ResultStyle, livery: Livery | null = null): THREE.MeshPhysicalMaterial {
  const { detail, tile, bump, tint, vary, ...params } = l;
  const m = new THREE.MeshPhysicalMaterial(params);
  const u: PartUniforms = {
    uDetail: { value: details.get(detail) },
    uTile: { value: new THREE.Vector2(...tile) },
    uAmt: { value: new THREE.Vector3(bump, tint, vary) },
    uFlat: { value: new THREE.Vector4(0, 0, 0, 0) },
    uFade: { value: 1 },
    uToRocket: { value: new THREE.Matrix4() },
    uRound: { value: 1 },
    uFinDefl: { value: 0 },
  };
  m.userData.u = u;
  const coat = livery && {
    uLivery: { value: livery.map as THREE.Texture },
    uTwill: { value: details.get("twill") },
    uLiv: { value: new THREE.Vector2(livery.carbon, livery.tip) },
  };
  m.customProgramCacheKey = () => (livery ? "part-painted" : "part");
  m.onBeforeCompile = (s) => {
    Object.assign(s.uniforms, style.uniforms, u, coat);
    s.vertexShader = s.vertexShader
      .replace(
        "#include <common>",
        `#include <common>
         attribute vec2 aM; attribute float aVal; attribute float aDepth; attribute vec2 aGrid; attribute float aFin;
         varying vec2 vM; varying float vVal; varying vec2 vGrid; varying float vHas; varying vec3 vAxis; varying float vAlong; varying vec3 vBody;
         uniform sampler2D uDefl; uniform float uDeflOn; uniform vec3 uDeflDir; uniform float uLen; uniform mat4 uToRocket; uniform float uFinDefl;`,
      )
      .replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
         vM = aM; vHas = aVal > -1e29 ? 1.0 : 0.0; vVal = aVal > -1e29 ? aVal : 0.0; vGrid = aGrid;
         vAxis = (modelViewMatrix*vec4(uToRocket[0][1],uToRocket[1][1],uToRocket[2][1],0.0)).xyz; vBody = (uToRocket*vec4(position,1.0)).xyz; vAlong = vBody.y/uLen;
         if (uDeflOn > 0.0) {
           vec3 rp = (uToRocket*vec4(transformed,1.0)).xyz; vec2 w = texture2D(uDefl,vec2(1.0-rp.y/uLen,0.5)).rg*uDeflOn;
           vec3 sh = uDeflDir*w.x + vec3(0.0,1.0,0.0)*dot(rp,uDeflDir)*w.y;
           transformed += transpose(mat3(uToRocket))*sh; transformed.z += aFin*uFinDefl*uDeflOn;
         }`,
      );
    s.fragmentShader = s.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
         varying vec2 vM; varying float vVal; varying vec2 vGrid; varying float vHas; varying vec3 vAxis; varying float vAlong; varying vec3 vBody;
         uniform float uLight; uniform float uLen; uniform float uRelief; uniform float uRound; float gData;
         uniform sampler2D uDetail; uniform vec2 uTile; uniform vec3 uAmt; uniform vec4 uFlat; uniform float uFade;
         uniform float uData; uniform vec2 uRange; uniform float uLog; uniform sampler2D uRamp; uniform float uBands; uniform float uIso; uniform float uMesh;
         vec4 gDet;
         ${livery ? PAINT : ""}
         float gridLine(vec2 g, float w){ vec2 d = max(fwidth(g),vec2(1e-6)); vec2 a = abs(fract(g-0.5)-0.5)/d; vec2 k = (1.0-smoothstep(w-0.5,w+0.5,a))*(1.0-smoothstep(0.25,0.6,d)); return max(k.x,k.y); }`,
      )
      .replace(
        "#include <color_fragment>",
        `#include <color_fragment>
         if (uFade < 0.999) { float n = fract(52.9829189*fract(dot(gl_FragCoord.xy,vec2(0.06711056,0.00583715)))); if (n > uFade) discard; }
         gDet = texture2D(uDetail,vM/uTile); ${livery ? "diffuseColor.rgb = paint(gDet);" : ""} diffuseColor.rgb *= mix(1.0,gDet.b*2.0,uAmt.y);
         // Results sweep over the rocket from the nose back. Under them the part is lit as plain
         // white, so the scene's own sun, shadows and flame give the colours their shape.
         gData = uData <= 0.0 ? 0.0 : uData >= 1.0 ? 1.0 : smoothstep(0.0,0.03,uData*1.16-0.05-(1.0-vAlong)); diffuseColor.rgb = mix(diffuseColor.rgb,vec3(1.0),gData);`,
      )
      .replace(
        "#include <roughnessmap_fragment>",
        `#include <roughnessmap_fragment>
         roughnessFactor = clamp(roughnessFactor*(1.0+(gDet.a-0.5)*1.6*uAmt.z),0.03,1.0); roughnessFactor = mix(roughnessFactor,0.34,gData);`,
      )
      .replace("#include <metalnessmap_fragment>", "#include <metalnessmap_fragment>\n metalnessFactor *= 1.0-gData;")
      .replace(
        "#include <normal_fragment_maps>",
        `#include <normal_fragment_maps>
         vec3 gT = vec3(0.0), gB = vec3(0.0);
         { vec3 q0 = dFdx(-vViewPosition), q1 = dFdy(-vViewPosition); vec2 s0 = dFdx(vM), s1 = dFdy(vM); vec3 N = normal; vec3 a = cross(q1,N), b = cross(N,q0);
           gT = a*s0.x+b*s1.x; gB = a*s0.y+b*s1.y; float dm = max(dot(gT,gT),dot(gB,gB)); float k = dm == 0.0 ? 0.0 : inversesqrt(dm); gT *= k; gB *= k;
           vec2 dn = (gDet.rg*2.0-1.0)*uAmt.x*faceDirection*(1.0-0.75*gData); normal = normalize(normal+gT*dn.x+gB*dn.y); }`,
      )
      .replace(
        "#include <clearcoat_normal_fragment_maps>",
        `#include <clearcoat_normal_fragment_maps>
         #ifdef USE_CLEARCOAT
           { vec2 dn = (gDet.rg*2.0-1.0)*uAmt.x*0.16; clearcoatNormal = normalize(clearcoatNormal+gT*dn.x+gB*dn.y); }
         #endif`,
      )
      .replace(
        "#include <opaque_fragment>",
        `#include <opaque_fragment>
         if (gData > 0.0) {
           vec3 dc; float has = step(0.999,vHas);
           if (uFlat.w > 0.5) { dc = uFlat.rgb; has = 1.0; }
           else {
             float v = uLog > 0.5 ? (log(max(vVal,1e-9))-log(uRange.x))/(log(uRange.y)-log(uRange.x)) : (vVal-uRange.x)/(uRange.y-uRange.x);
             v = clamp(v,0.0,1.0); float vb = v;
             if (uBands > 0.5) { float k = v*uBands, f = fwidth(k); float b = floor(k); vb = (b+smoothstep(1.0-min(f,0.5),1.0,k-b)+0.5)/uBands; vb = clamp(vb,0.5/uBands,1.0-0.5/uBands); }
             dc = texture2D(uRamp,vec2(vb*0.99609+0.00195,0.5)).rgb;
             if (uIso > 0.5) { float k = v*max(uBands,10.0); float f = max(fwidth(k),1e-5); float ln = 1.0-smoothstep(0.4,1.3,abs(fract(k-0.5)-0.5)/f); dc *= 1.0-ln*0.55*step(f,0.45); }
           }
           // No result here: plain grey with a fine hatch.
           if (has < 0.5) { float h = fract((gl_FragCoord.x+gl_FragCoord.y)/9.0); dc = mix(vec3(0.330),vec3(0.420),smoothstep(0.45,0.55,h)); }
           if (uMesh > 0.0) { float g = gridLine(vGrid,0.55)*uMesh; dc = mix(dc,dc*0.28,g*0.8); }
           // Light and shade, without tinting the legend's hue: how much light a white surface gets here.
           vec3 W = vec3(0.30,0.59,0.11); float li = dot(totalDiffuse,W)*uLight; float sh = 0.30+0.80*(1.0-exp(-1.9*li));
           // Turned away from the eye across the body's axis, the colour falls off to a dark edge, and a
           // strip light runs the length of it. Both are worked out across the axis, so they hold in steep views.
           vec3 A = normalize(vAxis), N = normalize(nonPerturbedNormal), V = normalize(vViewPosition);
           vec3 np = N-A*dot(N,A), vp = V-A*dot(V,A); float across = length(np)*uRound; np /= max(length(np),1e-3); vp /= max(length(vp),1e-3);
           float turn = mix(dot(N,V),dot(np,vp),smoothstep(0.35,0.7,across)); float rim = mix(0.26,1.10,pow(clamp(turn,0.0,1.0),1.05));
           vec3 l2 = normalize(vp+vec3(-0.75,0.35,0.0)); vec3 hv = l2+vp; hv = normalize(hv-A*dot(hv,A)); float g = max(0.0,dot(np,hv))*smoothstep(0.35,0.7,across);
           float shade = mix(1.0,sh*rim,uRelief); dc *= shade;
           float gloss = dot(totalSpecular,W)*uLight;
           dc += (vec3(1.0,0.96,0.90)*(0.85*pow(g,170.0)+min(gloss*0.9,mix(0.18,0.7,uRound)))+dc*0.75*pow(g,14.0))*uRelief*step(0.5,has);
           // The front of the sweep, a thin warm edge.
           float edge = uData < 1.0 ? gData*(1.0-smoothstep(0.03,0.075,uData*1.16-0.05-(1.0-vAlong))) : 0.0; dc += vec3(1.0,0.62,0.30)*edge*0.9;
           gl_FragColor.rgb = mix(gl_FragColor.rgb,dc,gData); gl_FragColor.a = mix(gl_FragColor.a,0.0,gData);
         }`,
      )
      .replace("#include <tonemapping_fragment>", "")
      .replace("#include <colorspace_fragment>", "")
      .replace("#include <fog_fragment>", "");
  };
  return m;
}

/** The see-through stand-in for a part that is being looked past: a pale edge, almost nothing face on. */
/** Outlined parts: pale against the landscape, dark against the studio's backdrop. */
export const GHOST_COLOUR = { value: new THREE.Color(1.15, 1.25, 1.4) };
export const GHOST_FILL = { value: 0.12 };

export function ghostMaterial(): THREE.ShaderMaterial {
  return new THREE.ShaderMaterial({
    transparent: true, depthWrite: false, toneMapped: false, side: THREE.FrontSide,
    blending: THREE.CustomBlending, blendSrc: THREE.SrcAlphaFactor, blendDst: THREE.OneMinusSrcAlphaFactor, blendSrcAlpha: THREE.ZeroFactor, blendDstAlpha: THREE.OneFactor,
    uniforms: { uAlpha: { value: 0 }, uColour: GHOST_COLOUR, uFill: GHOST_FILL },
    vertexShader: `varying vec3 vN; varying vec3 vV; void main(){ vec4 p = modelViewMatrix*vec4(position,1.0); vN = normalMatrix*normal; vV = -p.xyz; gl_Position = projectionMatrix*p; }`,
    fragmentShader: `varying vec3 vN; varying vec3 vV; uniform float uAlpha; uniform float uFill; uniform vec3 uColour;
      void main(){ float f = 1.0-abs(dot(normalize(vN),normalize(vV))); gl_FragColor = vec4(uColour,(uFill+0.8*pow(f,2.0))*uAlpha); }`,
  });
}

/** Clearcoat and detail for things that aren't rocket parts (the pad): same shader, no results. */
export function propMaterial(l: Look, details: DetailMaps): THREE.MeshPhysicalMaterial {
  return partMaterial(l, details, PLAIN);
}
const PLAIN = new ResultStyle();
