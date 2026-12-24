// Shader code shared by the sky, terrain, clouds and effects.

/** Hashes and noise. The `P` variants repeat every `p` cells, for tiling textures. */
export const NOISE = /* glsl */ `
float h11(float p){ p = fract(p*0.1031); p *= p+33.33; p *= p+p; return fract(p); }
float h21(vec2 p){ vec3 q = fract(vec3(p.xyx)*0.1031); q += dot(q, q.yzx+33.33); return fract((q.x+q.y)*q.z); }
vec2 h22(vec2 p){ vec3 q = fract(vec3(p.xyx)*vec3(0.1031,0.1030,0.0973)); q += dot(q, q.yzx+33.33); return fract((q.xx+q.yz)*q.zy); }
float h31(vec3 p){ p = fract(p*0.1031); p += dot(p, p.zyx+31.32); return fract((p.x+p.y)*p.z); }
vec3 h33(vec3 p){ p = fract(p*vec3(0.1031,0.1030,0.0973)); p += dot(p, p.yxz+33.33); return fract((p.xxy+p.yxx)*p.zyx); }
float vnoise(vec2 x){ vec2 i = floor(x), f = fract(x); f = f*f*f*(f*(f*6.0-15.0)+10.0);
  return mix(mix(h21(i),h21(i+vec2(1,0)),f.x), mix(h21(i+vec2(0,1)),h21(i+vec2(1,1)),f.x), f.y); }
float vnoiseP(vec2 x, vec2 p){ vec2 i = floor(x), f = fract(x); f = f*f*f*(f*(f*6.0-15.0)+10.0);
  return mix(mix(h21(mod(i,p)),h21(mod(i+vec2(1,0),p)),f.x), mix(h21(mod(i+vec2(0,1),p)),h21(mod(i+vec2(1,1),p)),f.x), f.y); }
float vnoise3(vec3 x){ vec3 i = floor(x), f = fract(x); f = f*f*(3.0-2.0*f);
  return mix(mix(mix(h31(i),h31(i+vec3(1,0,0)),f.x), mix(h31(i+vec3(0,1,0)),h31(i+vec3(1,1,0)),f.x), f.y),
             mix(mix(h31(i+vec3(0,0,1)),h31(i+vec3(1,0,1)),f.x), mix(h31(i+vec3(0,1,1)),h31(i+vec3(1,1,1)),f.x), f.y), f.z); }
float fbm(vec2 p, int n){ float v = 0.0, a = 0.5; mat2 r = mat2(0.8,0.6,-0.6,0.8);
  for (int i = 0; i < n; i++) { v += a*vnoise(p); p = r*p*2.03+17.3; a *= 0.5; } return v; }
float fbmP(vec2 x, vec2 p, int n){ float v = 0.0, a = 0.5, s = 0.0;
  for (int i = 0; i < n; i++) { v += a*vnoiseP(x+float(i)*3.0, p); s += a; x *= 2.0; p *= 2.0; a *= 0.5; } return v/s; }
float fbm3(vec3 p, int n){ float v = 0.0, a = 0.5; for (int i = 0; i < n; i++) { v += a*vnoise3(p); p = p*2.03+vec3(11.7,3.1,7.9); a *= 0.5; } return v; }
/** Repeating cells: x = distance to the nearest border, y = distance to the nearest centre, z = that cell's random number. */
vec3 cellsP(vec2 x, vec2 p){ vec2 n = floor(x), f = fract(x); vec2 mg = vec2(0), mr = vec2(0); float md = 8.0;
  for (int j=-1;j<=1;j++) for (int i=-1;i<=1;i++) { vec2 g = vec2(i,j); vec2 o = h22(mod(n+g,p)); vec2 r = g+o-f; float d = dot(r,r); if (d < md) { md = d; mr = r; mg = g; } }
  float b = 8.0;
  for (int j=-2;j<=2;j++) for (int i=-2;i<=2;i++) { vec2 g = mg+vec2(i,j); vec2 o = h22(mod(n+g,p)); vec2 r = g+o-f; if (dot(mr-r,mr-r) > 1e-5) b = min(b, dot(0.5*(mr+r), normalize(r-mr))); }
  return vec3(b, sqrt(md), h21(mod(n+mg,p)+7.7)); }
`;

/** Clean air: Rayleigh, dust (Mie) and ozone, per kilometre at sea level
 * (Hillaire 2020, "A Scalable and Production Ready Sky and Atmosphere"). */
export const ATMOSPHERE = /* glsl */ `
const float PI_A = 3.14159265;
const float RG = 6360.0;
const float RT = 6460.0;
const vec3 BR = vec3(5.802,13.558,33.1)*1e-3;
const vec3 BO = vec3(0.650,1.881,0.085)*1e-3;
uniform float uTurbidity;
void medium(float h, out vec3 sR, out float sM, out vec3 ext){
  float dr = exp(-h/8.0), dm = exp(-h/1.2)*uTurbidity, dz = max(0.0, 1.0-abs(h-25.0)/15.0);
  sR = BR*dr; sM = 3.996e-3*dm; ext = sR + vec3(sM + 0.6e-3*dm) + BO*dz; }
float hitSphere(vec3 o, vec3 d, float r){ float b = dot(o,d), c = dot(o,o)-r*r, q = b*b-c; if (q < 0.0) return -1.0; q = sqrt(q); float t = -b-q; return t > 0.0 ? t : (-b+q > 0.0 ? -b+q : -1.0); }
vec2 transUv(float h, float mu){ return vec2(clamp(0.5+0.5*atan(max(mu,-0.1975)*5.35)/1.3866, 0.0, 1.0), sqrt(clamp(h/100.0,0.0,1.0))); }
float phaseR(float c){ return 3.0/(16.0*PI_A)*(1.0+c*c); }
float phaseM(float c){ const float g = 0.8; return 3.0/(8.0*PI_A)*((1.0-g*g)*(1.0+c*c))/((2.0+g*g)*pow(1.0+g*g-2.0*g*c, 1.5)); }
`;

/** The sky's colour in a direction, from the sky-view table (one azimuth turn wide, finer near the horizon). */
export const SKY_LOOKUP = /* glsl */ `
uniform sampler2D uSkyView;
uniform vec3 uSunDir;
uniform vec3 uSunColour;
uniform float uSkyHorizon;
vec3 skyView(vec3 d){
  float az = atan(d.z, d.x)/6.2831853+0.5;
  float el = asin(clamp(d.y,-1.0,1.0))-uSkyHorizon;
  float span = el < 0.0 ? 1.5707963+uSkyHorizon : 1.5707963-uSkyHorizon;
  float v = 0.5+0.5*sign(el)*sqrt(clamp(abs(el)/span,0.0,1.0));
  vec3 c = textureLod(uSkyView, vec2(az, clamp(v,0.004,0.996)), 0.0).rgb;
  // Three sampled colours of clean air turn olive low down when the sun is low. Desert dust makes that band
  // pale and warm instead, and takes the green out of the blue above it.
  float low = smoothstep(0.36,0.12,uSunDir.y)*smoothstep(-0.12,0.0,uSunDir.y)*(1.0-0.7*smoothstep(0.55,0.97,dot(d,uSunDir))), e = max(el,0.0);
  float l = dot(c,vec3(0.2126,0.7152,0.0722));
  c *= 1.0+low*exp(-e*4.0)*vec3(0.05,-0.075,0.05);
  return mix(c, l*vec3(2.30,1.52,1.16), low*0.85*exp(-e*e*300.0));
}
`;

/** Air between the camera and a point: light lost on the way and haze added. Metres. */
export const AERIAL = /* glsl */ `
uniform float uSiteAlt;
uniform float uHaze;
vec3 aerial(vec3 c, vec3 wp, vec3 cam){
  vec3 v = wp-cam; float d = length(v); vec3 dir = v/max(d,1e-3);
  float h0 = max(0.0,cam.y+uSiteAlt)*1e-3, h1 = max(0.0,wp.y+uSiteAlt)*1e-3, dk = d*1e-3, dh = h1-h0;
  float ar = abs(dh) < 0.01 ? exp(-h0/8.0) : (exp(-h0/8.0)-exp(-h1/8.0))*8.0/dh;
  float g0 = max(0.0,cam.y)*1e-3, g1 = max(0.0,wp.y)*1e-3, dg = g1-g0;
  float am = abs(dg) < 0.01 ? exp(-g0/1.2) : (exp(-g0/1.2)-exp(-g1/1.2))*1.2/dg;
  vec3 tau = (vec3(5.802,13.558,33.1)*1e-3*ar + vec3(4.6e-3*uHaze*am))*dk;
  vec3 T = exp(-tau);
  vec3 s = skyView(normalize(vec3(dir.x, max(dir.y, sin(uSkyHorizon)+0.012), dir.z)));
  return c*T + s*(1.0-T);
}
`;
