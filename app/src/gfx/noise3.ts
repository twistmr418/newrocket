import * as THREE from "three";
import { FullScreenQuad } from "three/examples/jsm/postprocessing/Pass.js";
import { NOISE } from "./glsl";

const N = 64;
const made = new WeakMap<THREE.WebGLRenderer, THREE.WebGL3DRenderTarget>();

/**
 * Repeating noise in a block, for smoke and clouds, made once on the graphics
 * card. r: soft billows, g: round cells, b: finer cells, a: finer billows;
 * each spread over 0 to 1.
 */
export function noise3(renderer: THREE.WebGLRenderer): THREE.Texture {
  let t = made.get(renderer);
  if (t) return t.texture;
  t = new THREE.WebGL3DRenderTarget(N, N, N, { minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter, depthBuffer: false });
  t.texture.wrapS = t.texture.wrapT = t.texture.wrapR = THREE.RepeatWrapping;
  const bake = new THREE.ShaderMaterial({
    depthTest: false, depthWrite: false, toneMapped: false,
    uniforms: { z: { value: 0 } },
    vertexShader: `varying vec2 vUv; void main(){ vUv = uv; gl_Position = vec4(position.xy, 1.0, 1.0); }`,
    fragmentShader: `varying vec2 vUv; uniform float z; ${NOISE}
      float wor(vec3 x, float p){ x *= p; vec3 i = floor(x), f = fract(x); float d = 9.0; for (int a=-1;a<=1;a++) for (int b=-1;b<=1;b++) for (int c=-1;c<=1;c++) { vec3 g = vec3(a,b,c); vec3 r = g+h33(mod(i+g,p)+p)-f; d = min(d,dot(r,r)); } return max(0.0,1.0-sqrt(d)); }
      vec3 gr(vec3 i, float p){ return h33(mod(i,p)+p*3.7)*2.0-1.0; }
      float per(vec3 x, float p){ x *= p; vec3 i = floor(x), f = fract(x); vec3 u = f*f*f*(f*(f*6.0-15.0)+10.0);
        #define G(o) dot(gr(i+o,p),f-o)
        return mix(mix(mix(G(vec3(0,0,0)),G(vec3(1,0,0)),u.x),mix(G(vec3(0,1,0)),G(vec3(1,1,0)),u.x),u.y),mix(mix(G(vec3(0,0,1)),G(vec3(1,0,1)),u.x),mix(G(vec3(0,1,1)),G(vec3(1,1,1)),u.x),u.y),u.z); }
      void main(){ vec3 p = vec3(vUv,z);
        float a = per(p,4.0)+0.5*per(p,8.0)+0.25*per(p,16.0), d = per(p,8.0)+0.5*per(p,16.0)+0.25*per(p,24.0);
        float b = wor(p,4.0)*0.625+wor(p,8.0)*0.25+wor(p,16.0)*0.125, c = wor(p,8.0)*0.625+wor(p,16.0)*0.25+wor(p,24.0)*0.125;
        gl_FragColor = clamp(vec4(a*0.72+0.5,(b-0.05)*1.22,(c-0.05)*1.22,d*0.72+0.5),0.0,1.0); }`,
  });
  const q = new FullScreenQuad(bake);
  const was = renderer.getRenderTarget();
  for (let i = 0; i < N; i++) {
    bake.uniforms.z.value = (i + 0.5) / N;
    renderer.setRenderTarget(t, i);
    q.render(renderer);
  }
  renderer.setRenderTarget(was);
  bake.dispose();
  q.dispose();
  made.set(renderer, t);
  return t.texture;
}
