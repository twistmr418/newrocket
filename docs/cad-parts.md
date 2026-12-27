# 3D-printed parts from CAD (STEP)

Pick a tube in the app, then **Add inside → 3D-printed part (.step file)**.

- The STEP file is meshed in the app by OpenCascade
  ([occt-import-js](https://github.com/kovacsv/occt-import-js), LGPL-2.1,
  compiled to WebAssembly). Units come from the file.
- Choose which CAD axis points at the nose (the longest axis is picked by
  default). The part is centred on the rocket axis by its bounding box.
- The app measures the solid volume, length, widest diameter and centre of
  volume (divergence theorem on the closed mesh; `app/scripts/step-check.mjs`
  checks it against parts with known answers).
- Mass = filament density x solid volume x solid fraction. Densities are the
  manufacturers' ISO 1183 figures in the materials library. A slicer's weight
  estimate, or the scale, is better: type it in.
- The design stores the part as an OpenRocket mass component with that mass,
  length and centre of mass (`overridecg`), so OpenRocket still flies it. The
  STEP file and axis are kept in the part's comment
  (`RocketCooker STEP part: <path> | axis=<axis>`); the app draws the CAD model
  from that file and falls back to a plain mass if the file has moved.

Not yet: strength checks of CAD parts (FE on the CAD mesh), and CAD parts as
aerodynamic surfaces (a printed nose or fin can is drawn, but the airframe
shape for drag and stability still comes from the design's own parts).
