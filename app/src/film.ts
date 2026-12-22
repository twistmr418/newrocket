import { ArrayBufferTarget, Muxer } from "mp4-muxer";
import type { Stage } from "./stage";

export interface FilmPlan {
  width: number;
  height: number;
  fps: number;
  /** Flight time at each moment of the film, s. */
  at: (film: number) => number;
  length: number;
  readings: boolean;
}

export interface FilmHooks {
  /** Show the flight at this time. */
  seek: (t: number) => void;
  /** Words over the picture for this moment. */
  overlay: (ctx: CanvasRenderingContext2D, w: number, h: number, t: number) => void;
  progress: (done: number, total: number, perFrame: number) => void;
  cancelled: () => boolean;
}

const CODECS: [string, "avc" | "vp9"][] = [["avc1.640033", "avc"], ["avc1.64002a", "avc"], ["avc1.4d0028", "avc"], ["avc1.42e028", "avc"], ["vp09.00.51.08", "vp9"], ["vp09.00.40.08", "vp9"]];

async function pickCodec(p: { width: number; height: number; fps: number }) {
  if (typeof VideoEncoder === "undefined") return null;
  for (const [codec, kind] of CODECS) {
    const config: VideoEncoderConfig = {
      codec, width: p.width, height: p.height, framerate: p.fps, latencyMode: "quality",
      bitrate: Math.round(p.width * p.height * p.fps * (kind === "avc" ? 0.16 : 0.11)),
    };
    try {
      if ((await VideoEncoder.isConfigSupported(config)).supported) return { config, kind };
    } catch {
      /* try the next */
    }
  }
  return null;
}

/** Whether this window can write films at all. */
export async function canFilm(): Promise<boolean> {
  return (await pickCodec({ width: 1920, height: 1080, fps: 30 })) != null;
}

/**
 * The flight as a short film: real time round lift-off, burn-out, apogee,
 * each parachute and the landing, and the long stretches between them run
 * quickly. Speeds change smoothly. Returns flight time against film time.
 */
export function highlights(duration: number, events: number[], stretch = 4): { at: (film: number) => number; length: number } {
  const keep = events.map((t): [number, number] => [t - 1.6, t + 3.4]).concat([[0, 4], [duration - 3.5, duration]])
    .map(([a, b]): [number, number] => [Math.max(0, a), Math.min(duration, b)]).sort((a, b) => a[0] - b[0]);
  const blocks: [number, number][] = [];
  for (const [a, b] of keep) {
    const last = blocks[blocks.length - 1];
    // Too short a gap isn't worth speeding through.
    if (last && a < last[1] + stretch) last[1] = Math.max(last[1], b);
    else blocks.push([a, b]);
  }
  const step = 0.02;
  const rate = (t: number) => {
    for (let i = 0; i < blocks.length; i++) {
      if (t <= blocks[i][1]) {
        if (t >= blocks[i][0] || i === 0) return 1;
        const [a, b] = [blocks[i - 1][1], blocks[i][0]];
        const top = Math.max(1, ((b - a) / stretch) * 1.6);
        // Speeds up and slows down over the first and last third, in proportion to the speed itself.
        const k = Math.min(1, Math.min(t - a, b - t) / ((b - a) / 3));
        return Math.exp(Math.log(top) * k * k * (3 - 2 * k));
      }
    }
    return 1;
  };
  const curve = [0];
  let t = 0;
  while (t < duration && curve.length < 60 * 60 * 50) {
    t = Math.min(duration, t + rate(t) * step);
    curve.push(t);
  }
  return {
    length: (curve.length - 1) * step,
    at: (film) => {
      const k = Math.min(curve.length - 1, Math.max(0, film / step));
      const i = Math.min(curve.length - 2, Math.floor(k));
      return curve[i] + (curve[i + 1] - curve[i]) * (k - i);
    },
  };
}

/** Draw the flight frame by frame, each as good as it can be, into an MP4. Null when cancelled. */
export async function film(stage: Stage, plan: FilmPlan, hooks: FilmHooks): Promise<Blob | null> {
  const pick = await pickCodec(plan);
  if (!pick) throw new Error("This window can't write video. The browser preview in Chrome can.");
  const { width, height, fps } = plan;
  const target = new ArrayBufferTarget();
  const muxer = new Muxer({ target, fastStart: "in-memory", video: { codec: pick.kind, width, height, frameRate: fps } });
  let failed: unknown = null;
  const encoder = new VideoEncoder({ output: (c, m) => muxer.addVideoChunk(c, m), error: (e) => (failed = e) });
  encoder.configure(pick.config);
  const flat = document.createElement("canvas");
  flat.width = width;
  flat.height = height;
  const ctx = flat.getContext("2d", { alpha: false })!;
  const total = Math.max(1, Math.round(plan.length * fps));
  const started = performance.now();
  const breathe = () => new Promise<void>((r) => setTimeout(r));
  const end = stage.beginFilm(width, height);
  try {
    // Let the camera settle and the clouds resolve before the first frame.
    for (let i = 0; i < 40; i++) {
      hooks.seek(plan.at(0));
      stage.filmFrame(1 / fps);
      if (i % 5 === 0) await breathe();
    }
    for (let i = 0; i < total; i++) {
      if (hooks.cancelled()) return null;
      if (failed) throw failed;
      const t = plan.at(i / fps);
      hooks.seek(t);
      stage.filmFrame(1 / fps);
      ctx.drawImage(stage.renderer.domElement, 0, 0, width, height);
      if (plan.readings) hooks.overlay(ctx, width, height, t);
      const frame = new VideoFrame(flat, { timestamp: Math.round((i * 1e6) / fps), duration: Math.round(1e6 / fps) });
      encoder.encode(frame, { keyFrame: i % (fps * 2) === 0 });
      frame.close();
      hooks.progress(i + 1, total, (performance.now() - started) / (i + 1));
      await breathe();
      while (encoder.encodeQueueSize > 3 && !failed) await new Promise((r) => setTimeout(r, 4));
    }
    await encoder.flush();
    if (failed) throw failed;
    muxer.finalize();
    return new Blob([target.buffer], { type: "video/mp4" });
  } finally {
    if (encoder.state !== "closed") encoder.close();
    end();
  }
}
