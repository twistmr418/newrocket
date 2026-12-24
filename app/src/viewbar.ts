import type { Results } from "./results";
import type { Stage } from "./stage";

const icon = (d: string) => `<svg viewBox="0 0 20 20" width="19" height="19" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d}</svg>`;

const ICONS = {
  frame: icon(`<path d="M3.5 7V4.5a1 1 0 0 1 1-1H7M13 3.5h2.5a1 1 0 0 1 1 1V7M16.5 13v2.500a1 1 0 0 1-1 1H13M7 16.500H4.500a1 1 0 0 1-1-1V13"/><circle cx="10" cy="10" r="2.4"/>`),
  explode: icon(`<path d="M7 3.500h6v3H7zM7 8.500h6v3H7zM7 13.500h6v3H7z"/><path d="M4 6.200V3.200M2.7 4.4 4 3.100l1.3 1.300M4 13.800v3M2.7 15.6 4 16.900l1.3-1.3"/>`),
  isolate: icon(`<circle cx="10" cy="10" r="3" fill="currentColor" stroke="none"/><circle cx="10" cy="10" r="6.8" stroke-dasharray="2.2 2.070"/>`),
  through: icon(`<path d="M6.5 3h7v14h-7z" stroke-dasharray="2 1.9"/><path d="M8.5 9.500h3v5h-3z" fill="currentColor" stroke="none"/>`),
  section: icon(`<path d="M10 3.200a6.8 6.8 0 0 0 0 13.600z" fill="currentColor" stroke="none" opacity=".85"/><circle cx="10" cy="10" r="6.8"/><path d="M10 1.800v16.4"/>`),
  studio: icon(`<path d="M6 3h8l2.5 7h-13zM10 10v7M7.3 17h5.4"/>`),
  probe: icon(`<path d="M10 17s4.8-4.9 4.8-8.500a4.8 4.8 0 0 0-9.6 0C5.2 12.1 10 17 10 17z"/><circle cx="10" cy="8.4" r="1.6"/>`),
  path: icon(`<path d="M3.5 16.500C5 7.5 8.5 3.8 11 3.800c2.8 0 4.3 4.2 5.5 9.7" stroke-dasharray="2.6 2.2"/><circle cx="3.5" cy="16.5" r="1" fill="currentColor"/>`),
  image: icon(`<path d="M3 6.500h3.300L7.7 4.500h4.600l1.4 2H17v9H3z"/><circle cx="10" cy="10.8" r="2.7"/>`),
  film: icon(`<path d="M3 5.5h9.5v9H3zM12.5 8.7 17 6.2v7.6l-4.5-2.5"/>`),
  hide: icon(`<path d="M12 3.500h4.500V8M8 16.500H3.500V12M16.3 3.700l-5 5M3.7 16.300l5-5"/>`),
};
type Tool = keyof typeof ICONS;

export interface ViewActions {
  /** Turn the cut-away on or off. */
  section: (on: boolean) => void;
  /** Show temperatures if nothing readable is on the model; false when there is no check yet. */
  readings: () => boolean;
  image: () => void;
  film: () => void;
  hide: () => void;
  say: (text: string) => void;
}

/**
 * The tools beside the 3D view: framing, taking the rocket apart, looking
 * inside, and reading values. Each has a key, named in its tooltip.
 */
export class ViewBar {
  probing = false;
  private exploded = false;
  private through = false;
  private solo: number | null = null;
  /** The studio was opened to take the rocket apart, so closing puts the pad back. */
  private lent = false;
  private flight = false;
  private section = false;
  private angle: number | null = null;
  private full = false;
  selected: number | null = null;
  private buttons = new Map<Tool, HTMLButtonElement>();
  private panel: HTMLElement;

  constructor(
    private bar: HTMLElement,
    private stage: Stage,
    private results: Results,
    private act: ViewActions,
  ) {
    const add = (t: Tool, name: string, key: string, tip: string, toggle: boolean) => {
      const b = document.createElement("button");
      b.innerHTML = ICONS[t];
      b.dataset.tool = t;
      b.setAttribute("aria-label", name);
      if (toggle) b.setAttribute("aria-pressed", "false");
      b.dataset.tip = `<b>${name}<kbd>${key}</kbd></b>${tip}`;
      b.addEventListener("click", () => this.use(t));
      bar.append(b);
      this.buttons.set(t, b);
    };
    const rule = () => bar.append(Object.assign(document.createElement("hr"), {}));
    add("frame", "Fit to view", "F", "Brings the selected part, or the whole rocket, into view. Double-clicking a part does the same.", false);
    rule();
    add("explode", "Take apart", "E", "Slides every part out along the rocket, in the order it is built.", true);
    add("isolate", "Selected part only", "I", "Leaves the selected part and what is in it, with the rest as an outline.", true);
    add("through", "See through", "G", "Turns the airframe to an outline so the inside shows.", true);
    add("section", "Cut-away", "X", "Slices the airframe open. Turn the cut, or let it face you.", true);
    rule();
    add("probe", "Read values", "P", "Click the rocket to pin its temperature, heat flux or stress there. The reading follows the flight.", true);
    add("studio", "Studio", "S", "Photo-studio light on a plain background. Turn it off to see the rocket on its launch pad.", true);
    add("path", "Flight path", "L", "Shows or hides the line the rocket flew.", true);
    rule();
    add("image", "Save picture", "K", "Saves this view as a PNG at twice the screen's sharpness.", false);
    add("film", "Make a film", "R", "Draws the flight frame by frame at full quality and saves it as a video.", false);
    add("hide", "Hide panels", "Tab", "Nothing but the picture, until Tab or Escape.", false);

    this.panel = document.createElement("div");
    this.panel.className = "cut-panel";
    this.panel.hidden = true;
    this.panel.innerHTML = `
      <label for="cutTurn">Turn the cut</label><output id="cutOut">Faces you</output>
      <input type="range" id="cutTurn" min="-180" max="180" step="1" value="0">
      <button id="cutFace" aria-pressed="true">Face me</button>
      <button id="cutFull" aria-pressed="false" title="Slice tubes, couplers and rings too, not only the airframe">Cut everything</button>`;
    bar.after(this.panel);
    const turn = this.panel.querySelector<HTMLInputElement>("#cutTurn")!;
    turn.addEventListener("input", () => {
      this.angle = Number(turn.value);
      this.sync();
    });
    this.panel.querySelector("#cutFace")!.addEventListener("click", () => {
      this.angle = this.angle == null ? Math.round(((this.stage.rocket?.cutAngle ?? 0) * 180) / Math.PI) : null;
      if (this.angle != null) turn.value = String(this.angle);
      this.sync();
    });
    this.panel.querySelector("#cutFull")!.addEventListener("click", () => {
      this.full = !this.full;
      this.sync();
    });
    this.tooltips();
    this.sync();
  }

  /** Tooltips come quickly once one has been read, like a native toolbar's. */
  private tooltips() {
    const tip = document.createElement("div");
    tip.className = "bar-tip";
    tip.hidden = true;
    this.bar.after(tip);
    let timer = 0;
    let warm = 0;
    const show = (b: HTMLElement) => {
      tip.innerHTML = b.dataset.tip!;
      tip.hidden = false;
      tip.style.top = `${this.bar.offsetTop + b.offsetTop + b.offsetHeight / 2}px`;
      warm = performance.now();
    };
    const hide = () => {
      clearTimeout(timer);
      if (!tip.hidden) warm = performance.now();
      tip.hidden = true;
    };
    for (const b of this.buttons.values()) {
      b.addEventListener("pointerenter", () => {
        clearTimeout(timer);
        timer = window.setTimeout(() => show(b), performance.now() - warm < 500 ? 0 : 420);
      });
      b.addEventListener("pointerleave", hide);
      b.addEventListener("pointerdown", hide);
      b.addEventListener("focus", () => b.matches(":focus-visible") && show(b));
      b.addEventListener("blur", hide);
    }
  }

  use(t: Tool) {
    const s = this.stage;
    if (this.buttons.get(t)?.disabled) return;
    switch (t) {
      case "frame":
        if (s.studioOn && this.selected == null) s.toHero(900);
        else s.frame(this.selected);
        return;
      case "explode":
        this.explode(!this.exploded);
        return;
      case "isolate":
        if (this.solo == null && this.selected == null) return this.act.say("Click a part first, then show it on its own.");
        this.solo = this.solo == null ? this.selected : null;
        s.rocket?.isolate(this.solo);
        s.frame(this.solo);
        break;
      case "through":
        this.through = !this.through;
        s.rocket?.setSeeThrough(this.through);
        break;
      case "section":
        this.act.section(!this.section);
        return;
      case "studio":
        this.lent = false;
        s.setStudio(!s.studioOn, true);
        break;
      case "probe":
        this.probing = !this.probing;
        if (this.probing && !this.act.readings()) this.probing = false;
        if (!this.probing) this.results.clearProbes();
        break;
      case "path":
        s.pathOn = !s.pathOn;
        break;
      case "image":
        this.act.image();
        return;
      case "film":
        this.act.film();
        return;
      case "hide":
        this.act.hide();
        return;
    }
    this.sync();
  }

  private explode(on: boolean) {
    const s = this.stage;
    this.exploded = on;
    // It comes apart on a bench, not on the rail.
    if (on && !s.studioOn) {
      this.lent = true;
      s.setStudio(true);
    }
    s.rocket?.setExplode(on ? 1 : 0);
    if (!on && this.lent) {
      this.lent = false;
      s.toHero(700);
      setTimeout(() => !this.exploded && !this.flight && s.setStudio(false), 900);
    } else s.toHero(1300);
    this.sync();
  }

  /** The view or the rocket changed: what applies, and what stays on. */
  mode(mode: "model" | "xray" | "flight" | "landings") {
    const was = this.flight;
    this.flight = mode === "flight";
    this.section = mode === "xray";
    this.bar.hidden = mode === "landings";
    if (this.flight && this.exploded) {
      this.exploded = false;
      this.stage.rocket?.setExplode(0, true);
    }
    if (this.flight && this.lent) {
      this.lent = false;
      this.stage.setStudio(false);
    }
    void was;
    this.sync();
  }

  /** A new model was built (an edit, or another design): carry on as it was. */
  carry(sameDesign: boolean) {
    const r = this.stage.rocket;
    if (!r) return;
    if (!sameDesign) {
      this.exploded = this.through = false;
      this.solo = null;
    }
    r.setSeeThrough(this.through);
    if (this.exploded) r.setExplode(1, true);
    r.isolate(this.solo);
    this.sync();
  }

  select(index: number | null) {
    this.selected = index;
    // Picking another part while one is on its own moves on to it.
    if (this.solo != null && index != null && index !== this.solo) {
      this.solo = index;
      this.stage.rocket?.isolate(index);
      this.stage.frame(index);
    }
    this.sync();
  }

  /** Escape: back to the whole rocket. True if there was something to put back. */
  back(): boolean {
    if (this.probing) this.use("probe");
    else if (this.solo != null) this.use("isolate");
    else if (this.exploded) this.explode(false);
    else return false;
    return true;
  }

  sync() {
    const s = this.stage;
    const on: Partial<Record<Tool, boolean>> = {
      explode: this.exploded, isolate: this.solo != null, through: this.through, section: this.section, studio: s.studioOn, probe: this.probing, path: s.pathOn,
    };
    for (const [t, b] of this.buttons) {
      if (t in on) b.setAttribute("aria-pressed", String(on[t]));
      b.hidden = t === "path" || t === "film" ? !this.flight : ["explode", "section", "studio", "frame"].includes(t) && this.flight;
    }
    for (const hr of this.bar.querySelectorAll("hr")) {
      // No rule at the top of the bar.
      let p = hr.previousElementSibling as HTMLElement | null;
      while (p?.hidden) p = p.previousElementSibling as HTMLElement | null;
      hr.hidden = !p || p.tagName === "HR";
    }
    this.panel.hidden = !this.section;
    const r = s.rocket;
    if (r) {
      if (this.angle == null) r.freeCut();
      else r.turnCut((this.angle * Math.PI) / 180);
      r.setFullSection(this.full);
    }
    this.panel.querySelector("#cutFace")!.setAttribute("aria-pressed", String(this.angle == null));
    this.panel.querySelector("#cutFull")!.setAttribute("aria-pressed", String(this.full));
    this.panel.querySelector("#cutOut")!.textContent = this.angle == null ? "Faces you" : `${this.angle}°`.replace("-", "−");
    s.renderer.domElement.classList.toggle("probing", this.probing);
    s.invalidate(900);
  }
}
