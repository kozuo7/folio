import { Component, createRef, type ReactNode } from "react";

/*
 * Flies list rows between two layouts.
 *
 * Right before React changes the DOM we record where every row is on screen, mid-flight or not.
 * Right after, each row starts from that recorded spot and travels to its new one. Because the
 * start is always "where it is now", a rapid second toggle turns the rows around in mid-air.
 *
 *   [data-flight="<id>"]     a row; moves, and eases from its old width to its new one
 *   [data-flight-stack="n"]  the stack a row belongs to; sets its place in the stagger
 *   [data-flight-chrome]     headings and panels; these settle in or out in place behind the rows
 *
 * A flight only starts when `layout` changes, so ordinary re-renders never move anything.
 */

type Rect = { x: number; y: number; w: number; h: number };
type Chrome = { ghost: HTMLElement; rect: Rect; opacity: number };
type FocusSpot = { id: string; control: string; index: number };
type Spot = { rect: Rect; tint: string; stack: string };
type Snapshot = { regroup: boolean; rows: Map<string, Spot>; chrome: Chrome[]; focus: FocusSpot | null } | null;

type Props = {
  /** Identifies where every row sits. A change starts a flight. */
  layout: string;
  /** The arrangement rows fly between. Null for a different set of rows, which just appears. */
  mode: "list" | "grouped" | "focus" | null;
  children: ReactNode;
};

// Quick to leave, long soft arrival, and never past the target: no bounce.
const EASE_X = "cubic-bezier(0.34, 0.06, 0.08, 1)";
const EASE_Y = "cubic-bezier(0.22, 0.5, 0.1, 1)";
const STACK_STEP = 34;
const ROW_STEP = 9;
const MARGIN = 120;

const rectOf = (el: Element): Rect => {
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.top, w: r.width, h: r.height };
};
const onScreen = (r: Rect) => r.y + r.h > -MARGIN && r.y < window.innerHeight + MARGIN;
const stillness = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export class RowFlight extends Component<Props> {
  private root = createRef<HTMLDivElement>();
  private ghosts = createRef<HTMLDivElement>();
  private running: Animation[] = [];
  private flight = 0;

  private rows() {
    return Array.from(this.root.current?.querySelectorAll<HTMLElement>("[data-flight]") ?? []);
  }

  getSnapshotBeforeUpdate(prev: Props): Snapshot {
    const root = this.root.current;
    if (!root || prev.layout === this.props.layout) return null;
    if (!prev.mode || !this.props.mode) return { regroup: false, rows: new Map(), chrome: [], focus: null };
    const regroup = prev.mode !== this.props.mode;
    const rows = this.rows();
    const active = document.activeElement as HTMLElement | null;
    const home = active && root.contains(active) ? active.closest<HTMLElement>("[data-flight]") : null;
    const chrome: Chrome[] = [];
    if (regroup && !stillness()) {
      for (const el of root.querySelectorAll<HTMLElement>("[data-flight-chrome]")) {
        const style = getComputedStyle(el);
        const ghost = el.cloneNode(true) as HTMLElement;
        ghost.removeAttribute("data-flight-chrome");
        ghost.removeAttribute("tabindex");
        ghost.querySelectorAll("button").forEach((n) => n.remove());
        [ghost, ...ghost.querySelectorAll("[id]")].forEach((n) => n.removeAttribute("id"));
        for (const v of ["--cat", "--row-bg"]) ghost.style.setProperty(v, style.getPropertyValue(v));
        chrome.push({ ghost, rect: rectOf(el), opacity: Number(style.opacity) });
      }
    }
    return {
      regroup,
      rows: new Map(rows.map((el) => [el.dataset.flight!, { rect: rectOf(el), tint: getComputedStyle(el).backgroundColor, stack: el.dataset.flightStack ?? "0" }])),
      chrome,
      focus: home && active ? { id: home.dataset.flight!, control: active.dataset.control ?? "", index: rows.indexOf(home) } : null,
    };
  }

  componentDidUpdate(_prev: Props, _state: unknown, snap: Snapshot) {
    if (!snap) return;
    this.land();
    // Measure the destination after resetting the scroll, even when the user
    // opened a heading far down a long overview.
    if (snap.regroup && (_prev.mode === "focus" || this.props.mode === "focus")) {
      this.root.current?.closest(".main")?.scrollTo(0, 0);
    }
    this.restoreFocus(snap.focus);
    if (!stillness()) this.launch(snap, _prev.mode === "focus");
  }

  componentWillUnmount() {
    this.land();
  }

  /** Rows that changed parent were re-created; put the keyboard back where it was. */
  private restoreFocus(spot: FocusSpot | null) {
    if (!spot || (document.activeElement && document.activeElement !== document.body)) return;
    const rows = this.rows();
    const row = rows.find((r) => r.dataset.flight === spot.id) ?? rows[Math.min(spot.index, rows.length - 1)];
    const target = row?.querySelector<HTMLElement>(`[data-control="${spot.control}"]`) ?? row?.querySelector<HTMLElement>("[data-control]");
    target?.focus({ preventScroll: true });
  }

  /** Stop everything and leave the plain layout behind. */
  private land() {
    this.flight++;
    this.running.forEach((a) => a.cancel());
    this.running = [];
    this.ghosts.current?.replaceChildren();
    const root = this.root.current;
    if (!root) return;
    delete root.dataset.flying;
    for (const row of this.rows()) {
      row.classList.remove("is-flying");
      if (row.parentElement) row.parentElement.style.height = "";
    }
  }

  private launch(snap: NonNullable<Snapshot>, returning: boolean) {
    const { regroup } = snap;
    const root = this.root.current!;
    const rows = this.rows();
    // Read every final position before writing anything, so layout runs once.
    const plan = rows.map((el) => {
      const was = snap.rows.get(el.dataset.flight!);
      return { el, to: rectOf(el), from: was?.rect, tints: [was?.tint, getComputedStyle(el).backgroundColor], slot: rectOf(el.parentElement!).h };
    });
    const base = rectOf(root);
    const stackOf = (el: HTMLElement) => (returning ? snap.rows.get(el.dataset.flight!)?.stack : undefined) ?? el.dataset.flightStack ?? "0";
    const stacks = [...new Set(rows.map(stackOf))].sort((a, b) => Number(a) - Number(b));
    const place = new Map<string, number>();
    const closing = returning || this.props.mode === "list";

    for (const { el, from, to, tints, slot } of plan) {
      const stack = stackOf(el);
      const nth = place.get(stack) ?? 0;
      place.set(stack, nth + 1);
      if (!from) {
        this.run(el, [{ opacity: 0.4, transform: "translateY(3px)" }, { opacity: 1, transform: "none" }], { duration: 160, easing: "ease-out" });
        continue;
      }
      const dx = from.x - to.x;
      const dy = from.y - to.y;
      const dw = from.w - to.w;
      if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5 && Math.abs(dw) < 0.5) continue;
      if (!onScreen(from) && !onScreen(to)) continue;

      const order = stacks.indexOf(stack);
      const turn = regroup ? (closing ? stacks.length - 1 - order : order) : 0;
      const delay = Math.min(turn, 5) * STACK_STEP + (regroup ? Math.min(nth, 5) * ROW_STEP : 0);
      const duration = 360 + Math.min(90, Math.hypot(dx, dy) * 0.14);
      const timing = { duration, delay, fill: "backwards" as const };

      // The slot keeps its final height, so a row that is still wide can't nudge its neighbours.
      el.parentElement!.style.height = `${slot}px`;
      el.classList.add("is-flying");
      // Sideways and downward travel ease differently, which bends the path into a slight arc.
      this.run(el, [{ translate: `${dx}px 0` }, { translate: "0 0" }], { ...timing, easing: EASE_X });
      this.run(el, [{ transform: `translateY(${dy}px)` }, { transform: "translateY(0)" }], { ...timing, easing: EASE_Y });
      if (Math.abs(dw) >= 0.5) {
        // Rows fly at their compact size: they tuck in as they leave and only stretch out on arrival.
        const span = duration * 0.62;
        const wait = dw > 0 ? 0 : duration - span;
        this.run(el, [{ width: `${from.w}px` }, { width: `${to.w}px` }], { duration: span, delay: delay + wait, fill: "backwards", easing: dw > 0 ? EASE_Y : "cubic-bezier(0.4, 0, 0.1, 1)" });
      }
      if (tints[0] !== tints[1]) this.run(el, [{ backgroundColor: tints[0] }, { backgroundColor: tints[1] }], { ...timing, easing: "ease-out" });
    }

    if (regroup) {
      for (const { ghost, rect, opacity } of snap.chrome) {
        Object.assign(ghost.style, { position: "absolute", margin: "0", left: `${rect.x - base.x}px`, top: `${rect.y - base.y}px`, right: "auto", bottom: "auto", width: `${rect.w}px`, height: `${rect.h}px` });
        this.ghosts.current!.append(ghost);
        this.run(ghost, [{ opacity }, { opacity: 0 }], { duration: 130, easing: "ease-out", fill: "forwards" });
      }
      for (const el of root.querySelectorAll<HTMLElement>("[data-flight-chrome]")) {
        const turn = Math.min(Math.max(0, stacks.indexOf(el.dataset.flightStack ?? "0")), 5);
        this.run(el, [{ opacity: 0 }, { opacity: 1 }], { duration: 240, delay: turn * STACK_STEP, easing: "ease-out", fill: "backwards" });
      }
    }

    if (!this.running.length) return;
    root.dataset.flying = regroup ? "all" : "some";
    const flight = this.flight;
    void Promise.allSettled(this.running.map((a) => a.finished)).then(() => {
      if (flight === this.flight) this.land();
    });
  }

  private run(el: HTMLElement, frames: Keyframe[], options: KeyframeAnimationOptions) {
    this.running.push(el.animate(frames, options));
  }

  render() {
    return (
      <div className="flight" ref={this.root}>
        <div className="flight-ghosts" ref={this.ghosts} aria-hidden="true" />
        {this.props.children}
      </div>
    );
  }
}
