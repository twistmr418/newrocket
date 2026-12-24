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
  /** The height above the pad now and the round heights beside it, as shares of the highest point. */
  ladder: { now: number; marks: number[] };
}

/** One unit of the overlay for a picture this size, as on screen: a 900th of its height, less when upright. */
export const filmUnit = (w: number, h: number) => Math.min(h / 900, w / 1350, 4) * (h > w ? 1.45 : 1);

/** The app's own typeface at a weight and width, as a canvas font. */
export const filmFont = (size: number, weight = 400, wide = false) => `${wide ? "semi-expanded " : ""}${weight} ${size}px "Mona Sans Variable"`;

export function drawWords(ctx: CanvasRenderingContext2D, w: number, h: number, m: FilmWords) {
  const u = filmUnit(w, h);
  const edge = 56 * u;
  const base = h - 64 * u;
  const say = (s: string, x: number, y: number, size: number, alpha = 1, align: CanvasTextAlign = "left", weight = 400) => {
    ctx.font = filmFont(size * u, weight);
    ctx.textAlign = align;
    ctx.fillStyle = `rgba(255,255,255,${alpha})`;
    ctx.fillText(s, x, y);
    return ctx.measureText(s).width;
  };
  /** Large and set close, as on screen: figures or a name, then a small unit. */
  const large = (s: string, x: number, y: number, size: number, unit = "") => {
    ctx.font = filmFont(size * u, 400, true);
    ctx.textAlign = "left";
    ctx.fillStyle = "#fff";
    for (const c of s) {
      ctx.fillText(c, x, y);
      x += ctx.measureText(c).width - 0.04 * size * u;
    }
    if (unit) say(unit, x + 0.16 * size * u, y, size * 0.4);
  };
  ctx.save();
  ctx.textBaseline = "alphabetic";
  ctx.shadowColor = "rgba(0,0,0,.42)";
  ctx.shadowBlur = 7 * u;

  if (m.show.readings > 0) {
    ctx.globalAlpha = m.show.readings;
    say(m.clock, edge, edge + 20 * u, 26, 1, "left", 500);
    say(m.phase, edge, edge + 52 * u, 19, 0.82);
    say(m.camera, edge, edge + 80 * u, 19, 0.82);
    const [speed, height, ...rest] = m.readings;
    large(speed[1], edge, base - 46 * u, 104, speed[2]);
    let x = edge;
    for (const [name, value, unit] of rest) {
      x += say(name, x, base, 21, 0.82) + 9 * u;
      x += say([value, unit].filter(Boolean).join(" "), x, base, 21) + 26 * u;
    }
    // The ladder: height above the pad, up to the highest point.
    const [foot, tall] = [h * 0.67, h * 0.4];
    const rung = (k: number, wide: number, thick: number, alpha: number) => {
      ctx.fillStyle = `rgba(255,255,255,${alpha})`;
      ctx.fillRect(w - edge - wide * u, foot - tall * k - thick / 2, wide * u, thick);
    };
    for (const k of m.ladder.marks) rung(k, 16, Math.max(1, 1.2 * u), 0.55);
    rung(m.ladder.now, 38, Math.max(1.5, 1.8 * u), 1);
    say(`${height[1]} ${height[2]}`, w - edge, foot - tall * m.ladder.now - 14 * u, 24, 1, "right", 500);
  }
  if (m.show.title > 0) {
    ctx.globalAlpha = m.show.title;
    // Two lines when the name is long, broken as evenly as its words allow.
    const words = m.title[0].split(/\s+/);
    let cut = words.length;
    if (m.title[0].length > 16) for (let i = 1, best = Infinity; i < words.length; i++) {
      const longest = Math.max(words.slice(0, i).join(" ").length, words.slice(i).join(" ").length);
      if (longest < best) [best, cut] = [longest, i];
    }
    const lines = [words.slice(0, cut), words.slice(cut)].filter((l) => l.length).map((l) => l.join(" "));
    lines.forEach((l, i) => large(l, edge, base - (42 + 76 * (lines.length - 1 - i)) * u, 76));
    say(m.title[1], edge, base, 22, 0.85);
  }
  if (m.show.summary > 0) {
    ctx.globalAlpha = m.show.summary;
    const [first, ...rest] = m.summary;
    const top = base - rest.length * 36 * u - 14 * u;
    say(first[0], edge, top - 124 * u, 22, 0.9);
    large(first[1], edge, top, 128, first[2]);
    rest.forEach(([name, value, unit], i) => {
      const y = base - (rest.length - 1 - i) * 36 * u;
      say(name, edge, y, 22, 0.75);
      say([value, unit].filter(Boolean).join(" "), edge + 196 * u, y, 22);
    });
  }
  ctx.restore();
}
