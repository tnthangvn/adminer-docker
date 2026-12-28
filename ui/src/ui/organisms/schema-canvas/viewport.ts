import type { Box } from "@/client/schema-layout/layout";
import type { Place } from "@/client/schema-layout/saved-view";

export type View = { x: number; y: number; k: number };
export type Settled = View & { width: number; height: number };
export type Insets = { top: number; right: number; bottom: number; left: number };
type Point = { x: number; y: number };

export const NAMES_FROM = 0.17;
export const ROWS_FROM = 0.58;

const MAX_ZOOM = 2;
const MIN_ZOOM = 0.06;
const SETTLE_MS = 90;
const FLY_MS = 420;
const DRAG_THRESHOLD = 5;
const RENDER_EVERY = 300;
const RESTYLE_RATIO = 1.12;

export function zoomView(view: View, at: Point, factor: number, min: number): View {
  const k = Math.min(MAX_ZOOM, Math.max(min, view.k * factor));
  const ratio = k / view.k;
  return { k, x: at.x - (at.x - view.x) * ratio, y: at.y - (at.y - view.y) * ratio };
}

export function frameView(box: Box, size: { width: number; height: number }, insets: Insets, maxZoom: number): View {
  const width = Math.max(1, size.width - insets.left - insets.right);
  const height = Math.max(1, size.height - insets.top - insets.bottom);
  const k = Math.min(maxZoom, width / box.width, height / box.height);
  return {
    k,
    x: insets.left + (width - box.width * k) / 2 - box.x * k,
    y: insets.top + (height - box.height * k) / 2 - box.y * k,
  };
}

export function betweenViews(from: View, to: View, size: { width: number; height: number }, progress: number): View {
  const eased = 1 - (1 - progress) ** 3;
  const k = from.k * (to.k / from.k) ** eased;
  const share = Math.abs(to.k - from.k) < 1e-4 ? eased : (1 / k - 1 / from.k) / (1 / to.k - 1 / from.k);
  const along = (start: number, end: number, middle: number) => {
    const a = (middle - start) / from.k;
    const b = (middle - end) / to.k;
    return middle - (a + (b - a) * share) * k;
  };
  return { k, x: along(from.x, to.x, size.width / 2), y: along(from.y, to.y, size.height / 2) };
}

export function windowStart(middle: number, room: number, total: number): number {
  if (total <= room) return (total - room) / 2;
  return Math.min(total - room, Math.max(0, middle - room / 2));
}

const detailOf = (k: number) => (k < NAMES_FROM ? 0 : k < ROWS_FROM ? 1 : 2);

export function prefersStill(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export class Viewport {
  dragged = false;

  private stage: HTMLElement | null = null;
  private world: HTMLElement | null = null;
  private readonly flags = new Map<string, string>();
  private view: View = { x: 0, y: 0, k: 1 };
  private settled: Settled = { x: 0, y: 0, k: 1, width: 0, height: 0 };
  private styledZoom = 0;
  private touched = false;
  private content: Box = { x: 0, y: 0, width: 1, height: 1 };
  private readInsets: () => Insets = () => ({ top: 0, right: 0, bottom: 0, left: 0 });
  private frame = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private readonly settleListeners = new Set<() => void>();
  private readonly moveListeners = new Set<(view: Settled) => void>();

  subscribe = (listener: () => void) => {
    this.settleListeners.add(listener);
    return () => void this.settleListeners.delete(listener);
  };

  snapshot = () => this.settled;

  onMove(listener: (view: Settled) => void) {
    this.moveListeners.add(listener);
    listener(this.current());
    return () => void this.moveListeners.delete(listener);
  }

  attach = (stage: HTMLElement) => {
    this.stage = stage;
    this.world = stage.querySelector<HTMLElement>("[data-world]");
    for (const [name, value] of this.flags) stage.dataset[name] = value;
    const pointers = new Map<number, Point>();
    let last: Point & { spread: number } = { x: 0, y: 0, spread: 0 };
    let start: Point = last;

    const gather = () => {
      const points = [...pointers.values()];
      const bounds = stage.getBoundingClientRect();
      const [a, b] = points;
      return {
        x: points.reduce((sum, point) => sum + point.x, 0) / points.length - bounds.left,
        y: points.reduce((sum, point) => sum + point.y, 0) / points.length - bounds.top,
        spread: a && b ? Math.hypot(a.x - b.x, a.y - b.y) : 0,
      };
    };
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const bounds = stage.getBoundingClientRect();
      const distance = event.deltaY * (event.deltaMode ? 16 : 1);
      this.zoomAt(
        { x: event.clientX - bounds.left, y: event.clientY - bounds.top },
        Math.exp(-distance * (event.ctrlKey ? 0.01 : 0.0016)),
      );
    };
    const onDown = (event: PointerEvent) => {
      if (event.button) return;
      this.stop();
      pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
      last = gather();
      if (pointers.size > 1) return;
      this.dragged = false;
      start = last;
    };
    const onMove = (event: PointerEvent) => {
      if (!pointers.has(event.pointerId)) return;
      pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
      const now = gather();
      if (!this.dragged) {
        if (pointers.size < 2 && Math.hypot(now.x - start.x, now.y - start.y) < DRAG_THRESHOLD) return;
        this.dragged = true;
        for (const id of pointers.keys()) stage.setPointerCapture(id);
        stage.dataset.dragging = "";
      }
      const moved = { ...this.view, x: this.view.x + now.x - last.x, y: this.view.y + now.y - last.y };
      const factor = now.spread && last.spread ? now.spread / last.spread : 1;
      last = now;
      this.move(zoomView(moved, now, factor, this.minZoom()));
    };
    const onUp = (event: PointerEvent) => {
      pointers.delete(event.pointerId);
      if (pointers.size) last = gather();
      else delete stage.dataset.dragging;
    };
    const observer = new ResizeObserver(() => {
      if (this.touched) this.show(this.view);
      else this.fit(false);
    });

    stage.addEventListener("wheel", onWheel, { passive: false });
    stage.addEventListener("pointerdown", onDown);
    stage.addEventListener("pointermove", onMove);
    stage.addEventListener("pointerup", onUp);
    stage.addEventListener("pointercancel", onUp);
    observer.observe(stage);
    return () => {
      stage.removeEventListener("wheel", onWheel);
      stage.removeEventListener("pointerdown", onDown);
      stage.removeEventListener("pointermove", onMove);
      stage.removeEventListener("pointerup", onUp);
      stage.removeEventListener("pointercancel", onUp);
      observer.disconnect();
      this.stop();
      clearTimeout(this.timer);
      this.stage = null;
      this.world = null;
    };
  };

  setContent(width: number, height: number, readInsets: () => Insets) {
    this.content = { x: 0, y: 0, width: Math.max(1, width), height: Math.max(1, height) };
    this.readInsets = readInsets;
    if (!this.touched) this.fit(false);
  }

  place(): Place | null {
    if (!this.touched) return null;
    const { x, y, k } = this.view;
    const size = this.size();
    const { width, height } = this.content;
    return { x: (size.width / 2 - x) / k, y: (size.height / 2 - y) / k, k, width, height };
  }

  restore({ x, y, k, width, height }: Place) {
    if (width !== this.content.width || height !== this.content.height) return;
    const size = this.size();
    const zoom = Math.min(MAX_ZOOM, Math.max(this.minZoom(), k));
    this.move({ k: zoom, x: size.width / 2 - x * zoom, y: size.height / 2 - y * zoom });
  }

  flag(name: string, value: string | null) {
    if (value === null) this.flags.delete(name);
    else this.flags.set(name, value);
    if (!this.stage) return;
    if (value === null) delete this.stage.dataset[name];
    else this.stage.dataset[name] = value;
  }

  locate(clientX: number, clientY: number): View {
    const bounds = this.stage?.getBoundingClientRect();
    const { x, y, k } = this.view;
    return { x: (clientX - (bounds?.left ?? 0) - x) / k, y: (clientY - (bounds?.top ?? 0) - y) / k, k };
  }

  onScreen(x: number, y: number): DOMRect {
    const bounds = this.stage?.getBoundingClientRect();
    const { x: left, y: top, k } = this.view;
    return DOMRect.fromRect({ x: (bounds?.left ?? 0) + left + x * k, y: (bounds?.top ?? 0) + top + y * k });
  }

  fitZoom(): number {
    return frameView(this.content, this.size(), this.readInsets(), 1).k;
  }

  fit = (animate = true) => {
    this.goTo(frameView(this.content, this.size(), this.readInsets(), 1), animate);
    this.touched = false;
  };

  frameBox(box: Box, maxZoom = 1, animate = true) {
    this.goTo(frameView(box, this.size(), this.readInsets(), maxZoom), animate);
  }

  centre(box: Box, zoom = 1, animate = true) {
    const size = this.size();
    const insets = this.readInsets();
    const middle = insets.left + (size.width - insets.left - insets.right) / 2;
    const room = size.height - insets.top - insets.bottom;
    const top = insets.top + Math.max(0, (room - box.height * zoom) / 2);
    this.goTo({ k: zoom, x: middle - (box.x + box.width / 2) * zoom, y: top - box.y * zoom }, animate);
  }

  centreWithin(box: Box, zoom: number) {
    const { width, height } = this.size();
    const { top, right, bottom, left } = this.readInsets();
    this.goTo(
      {
        k: zoom,
        x: left - windowStart(box.x + box.width / 2, (width - left - right) / zoom, this.content.width) * zoom,
        y: top - windowStart(box.y + box.height / 2, (height - top - bottom) / zoom, this.content.height) * zoom,
      },
      false,
    );
  }

  lookAt(x: number, y: number) {
    const { width, height } = this.size();
    this.stop();
    this.move({ k: this.view.k, x: width / 2 - x * this.view.k, y: height / 2 - y * this.view.k });
  }

  pan(dx: number, dy: number) {
    this.stop();
    this.move({ ...this.view, x: this.view.x + dx, y: this.view.y + dy });
  }

  zoomBy(factor: number) {
    const { width, height } = this.size();
    this.zoomAt({ x: width / 2, y: height / 2 }, factor);
  }

  private zoomAt(at: Point, factor: number) {
    this.stop();
    this.move(zoomView(this.view, at, factor, this.minZoom()));
  }

  private minZoom() {
    return Math.min(MIN_ZOOM, frameView(this.content, this.size(), this.readInsets(), 1).k);
  }

  private size() {
    return { width: this.stage?.clientWidth ?? 0, height: this.stage?.clientHeight ?? 0 };
  }

  private current(): Settled {
    return { ...this.view, ...this.size() };
  }

  private stop() {
    cancelAnimationFrame(this.frame);
  }

  private goTo(target: View, animate: boolean) {
    this.stop();
    this.touched = true;
    if (!animate || prefersStill()) {
      this.show(target);
      return;
    }
    const from = this.view;
    const began = performance.now();
    const step = (now: number) => {
      const progress = Math.min(1, Math.max(0, (now - began) / FLY_MS));
      this.show(progress < 1 ? betweenViews(from, target, this.size(), progress) : target);
      if (progress < 1) this.frame = requestAnimationFrame(step);
    };
    this.frame = requestAnimationFrame(step);
  }

  private move(view: View) {
    this.touched = true;
    this.show(view);
  }

  private show(view: View) {
    this.view = view;
    if (!this.world) return;
    const { x, y, k } = view;
    this.world.style.willChange = "transform";
    this.world.style.transform = `translate(${x}px, ${y}px) scale(${k})`;
    const drift = k / this.styledZoom;
    if (!(drift < RESTYLE_RATIO && drift > 1 / RESTYLE_RATIO)) this.restyle();
    for (const listener of this.moveListeners) listener(this.current());

    clearTimeout(this.timer);
    const { settled } = this;
    const far = Math.max(Math.abs(settled.x - x), Math.abs(settled.y - y)) > RENDER_EVERY;
    if (far || detailOf(settled.k) !== detailOf(k)) this.publish();
    this.timer = setTimeout(() => {
      this.restyle();
      this.world?.style.removeProperty("will-change");
      this.publish();
    }, SETTLE_MS);
  }

  private restyle() {
    if (this.styledZoom === this.view.k) return;
    this.styledZoom = this.view.k;
    this.world?.style.setProperty("--k", String(this.view.k));
  }

  private publish() {
    this.settled = this.current();
    for (const listener of this.settleListeners) listener();
  }
}
