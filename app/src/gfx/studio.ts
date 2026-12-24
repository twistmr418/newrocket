import * as THREE from "three";
import { FullScreenQuad } from "three/examples/jsm/postprocessing/Pass.js";

/** Pixels across the shadow on the studio floor. */
const N = 512;

/** A photo studio: soft boxes, a seamless pale backdrop, and a floor that only shows a soft shadow. */
export class Studio {
  readonly group = new THREE.Group();
  readonly environment: THREE.Texture;
  private target: THREE.WebGLRenderTarget;
  private floor: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
  private shadow = [0, 1].map(() => new THREE.WebGLRenderTarget(N, N, { depthBuffer: true }));
  /** Looks up at the rocket from the floor. */
  private below = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1);
  /** Nearer the floor is darker. */
  private ink = new THREE.ShaderMaterial({
    side: THREE.DoubleSide,
    vertexShader: `void main(){ gl_Position = projectionMatrix*modelViewMatrix*vec4(position,1.0); }`,
    fragmentShader: `void main(){ gl_FragColor = vec4(0.0,0.0,0.0,pow(1.0-gl_FragCoord.z,1.4)); }`,
  });
  private blur = new THREE.ShaderMaterial({
    uniforms: { t: { value: null }, d: { value: new THREE.Vector2() } },
    depthTest: false, depthWrite: false, blending: THREE.NoBlending,
    vertexShader: `varying vec2 u; void main(){ u = uv; gl_Position = vec4(position.xy,0.0,1.0); }`,
    fragmentShader: `varying vec2 u; uniform sampler2D t; uniform vec2 d;
      void main(){ float a = 0.0, w = 0.0; for (int i = -12; i < 13; i++) { float k = exp(-float(i*i)/60.0); a += texture2D(t,u+d*float(i)).a*k; w += k; } gl_FragColor = vec4(0.0,0.0,0.0,a/w); }`,
  });
  private quad = new FullScreenQuad(this.blur);

  constructor(renderer: THREE.WebGLRenderer) {
    // One broad light overhead, a tall strip on each side, a pale floor, and two dark cards that draw the edges.
    const room = new THREE.Scene();
    room.background = new THREE.Color("#b9bcc2");
    const card = (w: number, h: number, x: number, y: number, z: number, power: number) => {
      const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(power, power, power), side: THREE.DoubleSide, toneMapped: false }));
      m.position.set(x, y, z);
      m.lookAt(0, 0, 0);
      room.add(m);
    };
    card(9, 5, 0, 7, -1, 7);
    card(2.2, 9, -8, 2, 2, 6.5);
    card(1.4, 9, 7.5, 1, -3.5, 5);
    card(12, 2, 0, 1.2, 9, 1.6);
    card(16, 16, 0, -6, 0, 0.95);
    card(3, 7, 4, 0, 8, 0.12);
    card(4, 3, -5, -1.5, 7, 0.16);
    const p = new THREE.PMREMGenerator(renderer);
    this.target = p.fromScene(room, 0.025, 0.1, 60);
    p.dispose();
    this.environment = this.target.texture;
    room.traverse((o) => {
      (o as THREE.Mesh).geometry?.dispose();
      ((o as THREE.Mesh).material as THREE.Material | undefined)?.dispose();
    });

    const back = new THREE.Mesh(
      new THREE.PlaneGeometry(2, 2),
      new THREE.ShaderMaterial({
        depthTest: false, depthWrite: false, toneMapped: false,
        vertexShader: `varying vec2 p; void main(){ p = position.xy; gl_Position = vec4(position.xy,1.0,1.0); }`,
        fragmentShader: `varying vec2 p; void main(){ float r = length(p*vec2(0.8,0.9)+vec2(0.0,0.1)); vec3 c = mix(vec3(0.915,0.915,0.902),vec3(0.735,0.750,0.785),smoothstep(0.0,1.5,r)); gl_FragColor = vec4(c,0.0); }`,
      }),
    );
    back.frustumCulled = false;
    back.renderOrder = -100;
    this.floor = new THREE.Mesh(
      new THREE.PlaneGeometry(2, 2),
      new THREE.MeshBasicMaterial({ map: this.shadow[0].texture, transparent: true, depthWrite: false, opacity: 0.5, toneMapped: false, side: THREE.DoubleSide, blending: THREE.CustomBlending, blendSrcAlpha: THREE.ZeroFactor, blendDstAlpha: THREE.OneFactor }),
    );
    // Laid out as the camera below sees it.
    this.floor.rotation.x = Math.PI / 2;
    this.floor.renderOrder = -50;
    this.group.add(back, this.floor);
    this.group.visible = false;
  }

  /** Draw the rocket's shadow: its outline from below, `reach` m to each side of `at` on the floor, blurred twice. */
  cast(renderer: THREE.WebGLRenderer, scene: THREE.Scene, at: THREE.Vector3, reach: number) {
    const cam = this.below;
    cam.left = cam.bottom = -reach;
    cam.right = cam.top = reach;
    cam.far = reach * 1.5;
    cam.position.copy(at);
    cam.up.set(0, 0, 1);
    cam.lookAt(at.x, at.y + 1, at.z);
    cam.updateProjectionMatrix();
    this.group.position.set(0, 0, 0);
    this.floor.position.copy(at);
    this.floor.scale.setScalar(reach);
    const [auto, was, env] = [renderer.shadowMap.autoUpdate, scene.overrideMaterial, scene.environment];
    renderer.shadowMap.autoUpdate = false;
    this.group.visible = false;
    scene.overrideMaterial = this.ink;
    scene.environment = null;
    renderer.setRenderTarget(this.shadow[0]);
    renderer.setClearColor(0x000000, 0);
    renderer.clear();
    renderer.render(scene, cam);
    scene.overrideMaterial = was;
    scene.environment = env;
    this.group.visible = true;
    for (const k of [2.6, 1.2])
      for (const [from, to, x, y] of [[0, 1, k, 0], [1, 0, 0, k]]) {
        this.blur.uniforms.t.value = this.shadow[from].texture;
        this.blur.uniforms.d.value.set(x / N, y / N);
        renderer.setRenderTarget(this.shadow[to]);
        this.quad.render(renderer);
      }
    renderer.setRenderTarget(null);
    renderer.shadowMap.autoUpdate = auto;
  }

  dispose() {
    this.target.dispose();
    for (const t of this.shadow) t.dispose();
    this.ink.dispose();
    this.blur.dispose();
    this.quad.dispose();
    this.group.traverse((o) => {
      (o as THREE.Mesh).geometry?.dispose();
      ((o as THREE.Mesh).material as THREE.Material | undefined)?.dispose();
    });
  }
}
