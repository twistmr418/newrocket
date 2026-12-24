import * as THREE from "three";
import { pass } from "./bake";

/** Half the width of the mapped country round the pad, m. */
export const REACH = 34000;
/** Half the width of the sharper picture of the lake bed, m. */
export const INNER = 5120;

const VERT_UV = "varying vec2 vUv;";

/**
 * The real country round the Black Rock Desert launch site in Nevada:
 * its elevation (AWS Terrain Tiles; 3DEP and SRTM, courtesy of the U.S.
 * Geological Survey) and its colour from orbit (contains modified
 * Copernicus Sentinel data 2026). Every launch is shown here; the flight's
 * own air and wind still come from its launch site settings.
 */
class LandPictures {
  readonly height = this.load(new URL("../assets/land/height.png", import.meta.url).href, false);
  readonly wide = this.load(new URL("../assets/land/wide.jpg", import.meta.url).href, true);
  readonly near = this.load(new URL("../assets/land/near.jpg", import.meta.url).href, true);
  private left = 3;
  private waiting: (() => void)[] = [];

  private load(url: string, colour: boolean): THREE.Texture {
    const t = new THREE.TextureLoader().load(url, () => {
      if (--this.left === 0) for (const f of this.waiting.splice(0)) f();
    });
    t.flipY = false;
    t.colorSpace = colour ? THREE.SRGBColorSpace : THREE.NoColorSpace;
    t.minFilter = colour ? THREE.LinearMipmapLinearFilter : THREE.NearestFilter;
    t.magFilter = colour ? THREE.LinearFilter : THREE.NearestFilter;
    t.generateMipmaps = colour;
    t.anisotropy = colour ? 8 : 1;
    return t;
  }

  /** Call `f` once all pictures are in (at once if they are). */
  ready(f: () => void) {
    if (this.left === 0) f();
    else this.waiting.push(f);
  }
}

let pictures: LandPictures | null = null;
export const landPictures = () => (pictures ??= new LandPictures());

/** Heights (r, m), slopes (g, b) and hollows (a) of the country, smoothed from its elevation data. */
export function drawMap(renderer: THREE.WebGLRenderer, target: THREE.WebGLRenderTarget) {
  const e = (REACH * 2) / target.width;
  pass(
    renderer, target,
    `${VERT_UV} uniform sampler2D h;
     float at(ivec2 i){ i = clamp(i,ivec2(0),textureSize(h,0)-1); vec2 c = texelFetch(h,i,0).rg*255.0; return (c.r*256.0+c.g)/40.0-20.0; }
     vec4 w(float f){ float g = 1.0-f; return vec4(g*g*g,4.0-6.0*f*f+3.0*f*f*f,4.0-6.0*g*g+3.0*g*g*g,f*f*f)/6.0; }
     float ground(vec2 uv){ vec2 p = uv*vec2(textureSize(h,0))-0.5; ivec2 i = ivec2(floor(p)); vec2 f = fract(p); vec4 a = w(f.x), b = w(f.y); float s = 0.0;
       for (int y = 0; y < 4; y++) for (int x = 0; x < 4; x++) s += at(i+ivec2(x-1,y-1))*a[x]*b[y]; return s; }
     void main(){ float e = ${(1 / target.width).toFixed(8)}; float c = ground(vUv), l = ground(vUv-vec2(e,0.0)), r = ground(vUv+vec2(e,0.0)), d = ground(vUv-vec2(0.0,e)), u = ground(vUv+vec2(0.0,e));
       gl_FragColor = vec4(c,(r-l)/${(2 * e).toFixed(4)},(u-d)/${(2 * e).toFixed(4)},clamp(((l+r+d+u)*0.25-c)/${e.toFixed(4)}*5.0+0.5,0.0,1.0)); }`,
    { h: { value: landPictures().height } },
  );
}

/** Where the hills stand in the sun's way: 1 in the sun, 0 in shade. */
export function drawHillShade(renderer: THREE.WebGLRenderer, target: THREE.WebGLRenderTarget, map: THREE.Texture, sun: THREE.Vector3) {
  const flat = Math.hypot(sun.x, sun.z) || 1e-3;
  pass(
    renderer, target,
    `${VERT_UV} uniform sampler2D m; uniform vec2 dir; uniform float rise;
     void main(){ float h = texture2D(m,vUv).r+3.0; float lit = 1.0; float d = 60.0;
       for (int i = 0; i < 72; i++) { vec2 u = vUv+dir*d/${(REACH * 2).toFixed(1)}; if (u.x < 0.0 || u.y < 0.0 || u.x > 1.0 || u.y > 1.0) break;
         float clear = (h+rise*d-texture2D(m,u).r)/d; lit = min(lit,clamp(0.5+clear*60.0,0.0,1.0)); if (lit <= 0.0) break; d = d*1.055+22.0; }
       gl_FragColor = vec4(lit); }`,
    { m: { value: map }, dir: { value: new THREE.Vector2(sun.x / flat, sun.z / flat) }, rise: { value: sun.y / flat } },
  );
}
