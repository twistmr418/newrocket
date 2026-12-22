import * as THREE from "three";

/** A photo studio: soft boxes, a seamless pale backdrop and a floor that only shows shadows. */
export class Studio {
  readonly group = new THREE.Group();
  readonly environment: THREE.Texture;
  private target: THREE.WebGLRenderTarget;

  constructor(renderer: THREE.WebGLRenderer) {
    const room = new THREE.Scene();
    const glow = (w: number, h: number, power: number, at: [number, number, number], colour = "#ffffff") => {
      const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(colour).multiplyScalar(power), side: THREE.DoubleSide, toneMapped: false }));
      m.position.set(...at);
      m.lookAt(0, 0, 0);
      room.add(m);
    };
    room.add(
      new THREE.Mesh(
        new THREE.SphereGeometry(30, 48, 32),
        new THREE.ShaderMaterial({
          side: THREE.BackSide, toneMapped: false,
          vertexShader: `varying vec3 d; void main(){ d = position; gl_Position = projectionMatrix*modelViewMatrix*vec4(position,1.0); }`,
          fragmentShader: `varying vec3 d; void main(){ float y = normalize(d).y; vec3 c = mix(vec3(0.50,0.50,0.51),vec3(0.20,0.21,0.23),smoothstep(-0.25,0.7,y)); gl_FragColor = vec4(c,1.0); }`,
        }),
      ),
    );
    // Tall key on the left, narrow edge lights behind, a broad top light.
    glow(5, 15, 7.5, [-11, 4, 7], "#fff6ea");
    glow(1.6, 16, 11, [12, 3, -7], "#eaf2ff");
    glow(1.4, 16, 8, [-9, 3, -11]);
    glow(12, 12, 2.6, [0, 14, 0]);
    glow(3, 12, 1.8, [12, 2, 8]);
    const p = new THREE.PMREMGenerator(renderer);
    this.target = p.fromScene(room, 0.012, 0.1, 60);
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
        fragmentShader: `varying vec2 p; void main(){ float r = length(p*vec2(0.72,0.9)-vec2(0.0,0.12)); vec3 c = mix(vec3(0.800,0.806,0.815),vec3(0.395,0.410,0.435),smoothstep(0.05,1.45,r)); gl_FragColor = vec4(c,0.0); }`,
      }),
    );
    back.frustumCulled = false;
    back.renderOrder = -100;
    const floor = new THREE.Mesh(new THREE.CircleGeometry(60, 64), new THREE.ShadowMaterial({ opacity: 0.34, toneMapped: false, depthWrite: false }));
    (floor.material as THREE.ShadowMaterial).blending = THREE.CustomBlending;
    (floor.material as THREE.ShadowMaterial).blendSrcAlpha = THREE.ZeroFactor;
    (floor.material as THREE.ShadowMaterial).blendDstAlpha = THREE.OneFactor;
    floor.rotation.x = -Math.PI / 2;
    floor.receiveShadow = true;
    floor.renderOrder = -50;
    this.group.add(back, floor);
    this.group.visible = false;
  }

  dispose() {
    this.target.dispose();
    this.group.traverse((o) => {
      (o as THREE.Mesh).geometry?.dispose();
      ((o as THREE.Mesh).material as THREE.Material | undefined)?.dispose();
    });
  }
}
