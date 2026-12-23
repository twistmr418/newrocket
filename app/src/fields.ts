import type { Layers, SceneData, Station } from "./types";

const top = (v: number[]) => v.reduce((a, b) => (b > a ? b : a), -Infinity);

/**
 * Hand the solver's histories to the parts they belong to, in the shape the
 * 3D model reads: nothing is worked out here beyond peaks of what was sent.
 */
export function adoptFields(scene: SceneData): SceneData {
  const f = scene.fields;
  if (!f) return scene;
  let [lo, hi] = [0, 0];
  for (const th of f.thermal) {
    const part = scene.parts.find((p) => p.component === th.component);
    if (!part) continue;
    const layers = (l: Layers) => {
      for (const q of l.flux) {
        if (q < lo) lo = q;
        if (q > hi) hi = q;
      }
      return { mid: l.mid, inner: l.inner, flux: l.flux };
    };
    part.stations = th.stations
      .map((s): Station => ({
        x: s.x, chord: s.chord, span: s.span, peak: top(s.outer), history: s.outer.map((v, i) => [th.time[i], v]), ...layers(s),
        around: s.around.map((a) => ({ azimuth: a.azimuth, peak: top(a.outer), surface: a.outer, ...layers(a) })),
      }))
      .sort((a, b) => a.x - b.x);
  }
  scene.flux_min = lo;
  scene.flux_peak = hi;
  const st = f.structural;
  if (!st) return scene;
  for (const t of st.tubes) {
    const part = scene.parts.find((p) => p.component === t.component);
    if (!part) continue;
    part.stress = { time: st.time, x: t.x, radius: t.radius, axial: t.axial, bending: t.bending };
    part.stress_profile = t.x.map((x, k) => [x, top(t.axial.map((row, i) => Math.max(0, row[k]) + Math.abs(t.bending[i][k])))]);
    part.allowable = t.allowable;
    part.allowable_label = t.allowable_label;
  }
  for (const n of st.fins) {
    const part = scene.parts.find((p) => p.component === n.component);
    if (!part) continue;
    // A stage that has dropped away has no load after that.
    const live = n.root.map((v, i) => (v == null ? -1 : i)).filter((i) => i >= 0);
    const tip = live.map((i) => n.deflection[i]?.[n.span.length - 1] ?? NaN);
    const best = live.reduce((a, i) => ((n.deflection[i]?.[n.span.length - 1] ?? 0) > (n.deflection[a]?.[n.span.length - 1] ?? 0) ? i : a), live[0]);
    const shape = n.deflection[best];
    const end = shape?.[n.span.length - 1] ?? 0;
    part.fin = {
      time: live.map((i) => st.time[i]), stress: live.map((i) => n.root[i]!), along: n.span.map((s, k) => [s, n.share[k]]),
      bent: shape && end > 0 ? { tip, along: n.span.map((s, k) => [s, shape[k] / end]) } : undefined,
    };
    part.allowable = n.allowable;
    part.allowable_label = n.allowable_label;
  }
  const ok = st.deflection.map((d, i) => (d ? i : -1)).filter((i) => i >= 0);
  scene.deflection = { time: ok.map((i) => st.time[i]), x: st.x, w: ok.map((i) => st.deflection[i]!), note: st.deflection_note ?? undefined };
  return scene;
}
