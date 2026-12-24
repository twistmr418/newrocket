/**
 * The words over a saved film, drawn to match the ones on screen: the clock
 * and the readings in flight, the rocket's name over the pad, and what the
 * flight came to at the end.
 */
export interface FilmWords {
  clock: string;
  phase: string;
  camera: string;
  /** Name, value and unit; the first two are drawn large. */
  readings: [string, string, string][];
  title: [string, string];
  summary: [string, string, string][];
  /** How strongly each layer shows, 0 to 1. */
  show: { title: number; readings: number; summary: number };
  /** The flight's height over time: time, height, and the moments along it. */
  path: { t: number[]; y: number[]; now: number; end: number; marks: [number, string][] };
}

const ORANGE = "#ff6a2c";

/** One unit of the overlay for a picture this size, as on screen: a 900th of its height, less when upright. */
export const filmUnit = (w: number, h: number) => Math.min(h / 900, w / 1350, 4) * (h > w ? 1.45 : 1);

export function drawWords(ctx: CanvasRenderingContext2D, w: number, h: number, m: FilmWords) {
  const u = filmUnit(w, h);
  const tall = h > w;
  const edge = 56 * u;
  const base = h - 64 * u;
  const font = (size: number, weight: number) => {
    ctx.font = `${weight} ${size * u}px Archivo`;
    ctx.fontVariantCaps = "normal";
  };
  const say = (s: string, x: number, y: number, size: number, weight = 500, alpha = 1, align: CanvasTextAlign = "left") => {
    font(size, weight);
    ctx.textAlign = align;
    ctx.fillStyle = `rgba(255,255,255,${alpha})`;
    ctx.fillText(s, x, y);
    return ctx.measureText(s).width;
  };
  /** Figures of equal width, so a running number doesn't shiver. */
  const figures = (s: string, x: number, y: number, size: number, weight = 600) => {
    font(size, weight);
    ctx.textAlign = "center";
    ctx.fillStyle = "#fff";
    const wide = Math.max(...[..."0123456789"].map((c) => ctx.measureText(c).width));
    for (const c of s) {
      const a = /\d/.test(c) ? wide : ctx.measureText(c).width;
      ctx.fillText(c, x + a / 2, y);
      x += a;
    }
    return x;
  };
  ctx.save();
  ctx.textBaseline = "alphabetic";
  const dark = Math.max(m.show.readings, m.show.summary, m.show.title * 0.8);
  if (dark > 0) {
    ctx.globalAlpha = dark;
    const foot = ctx.createLinearGradient(0, h, 0, h * 0.7);
    for (const [k, a] of [[0, 0.62], [0.4, 0.24], [0.73, 0.06], [1, 0]]) foot.addColorStop(k, `rgba(0,0,0,${a})`);
    ctx.fillStyle = foot;
    ctx.fillRect(0, h * 0.7, w, h * 0.3);
    const head = ctx.createLinearGradient(0, 0, 0, h * 0.16);
    for (const [k, a] of [[0, 0.3], [0.56, 0.08], [1, 0]]) head.addColorStop(k, `rgba(0,0,0,${a})`);
    ctx.fillStyle = head;
    ctx.fillRect(0, 0, w, h * 0.16);
  }
  ctx.shadowColor = "rgba(0,0,0,.42)";
  ctx.shadowBlur = 7 * u;

  if (m.show.readings > 0) {
    ctx.globalAlpha = m.show.readings;
    figures(m.clock, edge, edge + 22 * u, 34);
    say(m.phase, edge, edge + 52 * u, 20, 500, 0.86);
    say(m.camera, w - edge, edge + 20 * u, 20, 500, 0.86, "right");
    const row = tall ? base - 150 * u : base;
    m.readings.slice(0, 2).forEach(([name, value, unit], i) => {
      const x = edge + i * 232 * u;
      say(name, x + 2 * u, row - 66 * u, 19, 500, 0.78);
      const e = figures(value, x, row, 64);
      say(unit, e + 9 * u, row, 22, 500, 0.78);
    });
    m.readings.slice(2, 4).forEach(([name, value, unit], i) => {
      const x = edge + (474 + i * 122) * u;
      say(name, x, row - 38 * u, 19, 500, 0.78);
      const e = figures(value, x, row - 3 * u, 28);
      if (unit) say(unit, e + 6 * u, row - 3 * u, 21, 500, 0.8);
    });
    trace(ctx, m.path, tall ? edge : w - edge - 560 * u, w - edge, base, 74 * u, u, say);
  }
  if (m.show.title > 0) {
    ctx.globalAlpha = m.show.title;
    say(m.title[0], edge, base - 34 * u, 54, 600);
    say(m.title[1], edge + 2 * u, base + 10 * u, 24, 500, 0.86);
  }
  if (m.show.summary > 0) {
    ctx.globalAlpha = m.show.summary;
    let x = edge;
    let y = tall ? base - 150 * u : base;
    m.summary.forEach(([name, value, unit], i) => {
      if (tall && i === 2) [x, y] = [edge, base];
      say(name, x + 2 * u, y - 72 * u, 21, 500, 0.86);
      const e = figures(value, x, y, 74);
      const end = e + 10 * u + say(unit, e + 10 * u, y, 24, 500, 0.86);
      x = Math.max(x + 330 * u, end + 40 * u);
    });
  }
  ctx.restore();
}

/** Height over the whole flight, with the part flown so far in orange. */
function trace(ctx: CanvasRenderingContext2D, p: FilmWords["path"], x0: number, x1: number, y0: number, tall: number, u: number, say: (s: string, x: number, y: number, size: number, weight?: number, alpha?: number, align?: CanvasTextAlign) => number) {
  if (p.t.length < 2 || !(p.end > 0)) return;
  const top = Math.max(1, ...p.y);
  // The same square-root time as the timeline, so the first seconds have room.
  const px = (t: number) => x0 + (x1 - x0) * Math.sqrt(Math.min(1, Math.max(0, t / p.end)));
  const py = (v: number) => y0 - (Math.max(0, v) / top) * tall;
  const line = (until: number) => {
    ctx.beginPath();
    p.t.forEach((t, i) => {
      if (t <= until && Number.isFinite(p.y[i])) ctx.lineTo(px(t), py(p.y[i]));
    });
  };
  ctx.lineJoin = "round";
  line(Infinity);
  ctx.strokeStyle = "rgba(255,255,255,.4)";
  ctx.lineWidth = 2 * u;
  ctx.stroke();
  const now = Math.max(0, p.now);
  let i = p.t.findIndex((t) => t >= now);
  if (i < 0) i = p.t.length - 1;
  const k = i > 0 ? (now - p.t[i - 1]) / (p.t[i] - p.t[i - 1] || 1) : 0;
  const at = [px(now), py(i > 0 ? p.y[i - 1] + (p.y[i] - p.y[i - 1]) * Math.min(1, k) : p.y[0])] as const;
  line(now);
  ctx.lineTo(...at);
  ctx.strokeStyle = ORANGE;
  ctx.lineWidth = 3.2 * u;
  ctx.stroke();
  ctx.beginPath();
  ctx.moveTo(x0, y0 + 9 * u);
  ctx.lineTo(x1, y0 + 9 * u);
  ctx.strokeStyle = "rgba(255,255,255,.3)";
  ctx.lineWidth = 1.4 * u;
  ctx.stroke();
  let free = -Infinity;
  for (const [t, name] of p.marks) {
    const x = px(t);
    const past = now >= t;
    ctx.beginPath();
    ctx.moveTo(x, y0 + 4 * u);
    ctx.lineTo(x, y0 + 14 * u);
    ctx.strokeStyle = `rgba(255,255,255,${past ? 0.95 : 0.5})`;
    ctx.lineWidth = 2 * u;
    ctx.stroke();
    ctx.font = `500 ${18 * u}px Archivo`;
    const half = ctx.measureText(name).width / 2;
    const c = Math.min(x1 - half, Math.max(x0 + half, x));
    if (c - half < free) continue;
    say(name, c, y0 + 35 * u, 18, 500, past ? 0.95 : 0.62, "center");
    free = c + half + 14 * u;
  }
  ctx.beginPath();
  ctx.arc(at[0], at[1], 6.5 * u, 0, Math.PI * 2);
  ctx.fillStyle = "#fff";
  ctx.fill();
}
