// The page's side of one view, whichever it is: the host of `bramble:screen` (decision 0098) for one
// <canvas>. It tells the view its screen and the input that is its own, and keeps the way out: the view
// is asked whether it goes a step back, never whether it may be left.

import type { Answer, Deed, Edges, FromView, Input, Setting, ToView, Trial, Uses } from './view-words.js';

/** What the page around a view does for it. */
export interface Around {
  /** The words that belong beside the picture. */
  say(line: string): void;
  /** The view has started, or is at its end, with a sentence for the person. */
  state(is: 'on' | 'failed' | 'closed', sentence?: string): void;
  /** The person leaves the view: out of the whole screen, or on to the rest of the page. */
  out(): void;
}

/**
 * How long a view has, in milliseconds: to say that it went a step back; to put away its things; to give
 * a sign of life once the person has left it, before it is taken for one that hangs.
 */
const BACK = 300;
const CLOSE = 1000;
const SIGN = 3000;
/** Escape held for this long leads out, whatever the view said. */
const HELD = 800;

const BUTTONS = ['main', 'middle', 'second'] as const;
const later = (ms: number): Promise<undefined> => new Promise((r) => setTimeout(() => r(undefined), ms));

/** Why this page can show no view: a sentence, and nothing if it can. */
export function missing(): string {
  // Said first: at such an address every browser hides WebGPU, however new it is.
  if (!isSecureContext) return 'at this address: browsers give WebGPU only to secure pages, https or localhost.';
  if (!('gpu' in navigator)) return 'in this browser: it has no WebGPU here.';
  if (!('Suspending' in WebAssembly)) return 'in this browser: it does not run WebAssembly that waits (JSPI).';
  return '';
}

interface Waiting {
  answer: (word: Answer) => void;
  fail: (error: Error) => void;
}

export class ViewHost {
  private readonly worker = new Worker('view.js', { type: 'module' });
  private readonly waiting: Waiting[] = [];
  private uses: Uses = { keys: { tag: 'none' }, scroll: false };
  private readonly watched = new AbortController();
  private readonly observers: { disconnect(): void }[] = [];
  /** The pointers that are down, or a mouse that is over the view. */
  private readonly here = new Map<number, 'finger' | 'pen' | 'mouse'>();
  private inSight = true;
  /** The view's own code runs: from here on silence is the view's, not the network's. */
  private begun = false;
  private hold: ReturnType<typeof setTimeout> | undefined;
  setting: Setting;
  /** For the checks: how the start went. */
  times: Record<string, number> | undefined;
  failed: Error | undefined;

  constructor(
    readonly canvas: HTMLCanvasElement,
    component: string,
    private readonly around: Around,
    trial: Trial = {},
  ) {
    const dark = matchMedia('(prefers-color-scheme: dark)');
    const calm = matchMedia('(prefers-reduced-motion: reduce)');
    const seen = (): boolean => !document.hidden && this.inSight;
    this.setting = {
      ...this.size(),
      covered: { left: 0, top: 0, right: 0, bottom: 0 },
      shown: seen(),
      focused: document.activeElement === canvas && document.hasFocus(),
      dark: dark.matches,
      calm: calm.matches,
    };
    this.worker.onmessage = ({ data }: MessageEvent<FromView>) => this.hear(data);
    // Without a message, a part of the Worker could not be fetched.
    this.worker.onerror = (e) => this.fail(e.message ? 'It stopped: ' + e.message : 'It could not be loaded.', e.message || 'the Worker of the view did not load');
    const surface = canvas.transferControlToOffscreen();
    this.tell({ kind: 'start', component, canvas: surface, setting: this.setting, trial }, [surface]);

    const { signal } = this.watched;
    dark.addEventListener('change', () => this.change({ dark: dark.matches }), { signal });
    calm.addEventListener('change', () => this.change({ calm: calm.matches }), { signal });
    document.addEventListener('visibilitychange', () => this.change({ shown: seen() }), { signal });
    canvas.addEventListener('focus', () => this.change({ focused: true }), { signal });
    canvas.addEventListener('blur', () => this.change({ focused: false }), { signal });
    const sight = new IntersectionObserver((entries) => {
      this.inSight = entries.at(-1)!.isIntersecting;
      this.change({ shown: seen() });
    });
    sight.observe(canvas);
    const sized = new ResizeObserver(([entry]) => this.change(this.size(entry)));
    try {
      sized.observe(canvas, { box: 'device-pixel-content-box' });
    } catch {
      sized.observe(canvas);
    }
    this.observers.push(sight, sized);
    this.listen(signal);
  }

  /** So far in from its edges the page has laid something over the view, in the page's pixels. */
  cover(css: Edges): void {
    const { scale } = this.setting;
    const pixels = (n: number): number => Math.round(n * scale);
    this.change({ covered: { left: pixels(css.left), top: pixels(css.top), right: pixels(css.right), bottom: pixels(css.bottom) } });
  }

  /** The person wants back: a step within the view if it has one, else out. */
  async back(): Promise<void> {
    const answer = await Promise.race([this.ask({ kind: 'back' }).catch(() => undefined), later(BACK)]);
    if (answer?.kind === 'back' && answer.stays) return;
    clearTimeout(this.hold);
    this.around.out();
  }

  /**
   * The person went on to something else and the view stays, unseen. One that hangs would go on
   * using the machine: it is ended.
   */
  async left(): Promise<void> {
    if (this.failed || !this.begun) return;
    const silent = await Promise.race([this.ask({ kind: 'look' }).then(() => false, () => false), later(SIGN).then(() => true)]);
    if (silent) this.fail('It hung, and was ended.', 'the view gave no sign of life');
  }

  /** Ends the view, after a moment for it to put away its things. */
  async close(): Promise<void> {
    this.unwatch();
    if (!this.failed) await Promise.race([this.ask({ kind: 'close' }).catch(() => undefined), later(CLOSE)]);
    this.end(new Error('the view is closed'));
    this.around.state('closed');
  }

  tell(word: ToView, move: Transferable[] = []): void {
    this.worker.postMessage(word, move);
  }

  /** A view at its end answers nothing more: it is said to whoever waits. */
  ask(word: ToView): Promise<Answer> {
    return new Promise((answer, fail) => {
      if (this.failed) return fail(this.failed);
      this.waiting.push({ answer, fail });
      this.tell(word);
    });
  }

  private hear(word: FromView): void {
    if (word.kind === 'say') this.around.say(word.line);
    else if (word.kind === 'begun') this.begun = true;
    else if (word.kind === 'uses') this.uses = word.uses;
    else if (word.kind === 'started') {
      this.times = word.times;
      this.around.state('on');
    } else if (word.kind === 'failed') this.fail(word.sentence, word.error);
    else this.waiting.shift()?.answer(word);
  }

  private fail(sentence: string, error: string): void {
    if (this.failed) return;
    console.error(error);
    this.end(new Error(error));
    this.around.state('failed', sentence);
  }

  private end(why: Error): void {
    this.failed ??= why;
    this.unwatch();
    this.worker.terminate();
    for (const { fail } of this.waiting.splice(0)) fail(why);
  }

  /** Hears of nothing more. */
  private unwatch(): void {
    this.watched.abort();
    clearTimeout(this.hold);
    for (const observer of this.observers) observer.disconnect();
  }

  private change(part: Partial<Setting>): void {
    const next = { ...this.setting, ...part };
    if (JSON.stringify(next) === JSON.stringify(this.setting)) return;
    this.setting = next;
    this.tell({ kind: 'change', setting: next });
  }

  private size(entry?: ResizeObserverEntry): Pick<Setting, 'width' | 'height' | 'scale'> {
    const box = this.canvas.getBoundingClientRect();
    // Laid out nowhere, it keeps the size it had: a picture has one.
    if (this.setting && (box.width === 0 || box.height === 0)) return this.setting;
    const scale = devicePixelRatio;
    const exact = entry?.devicePixelContentBoxSize?.[0];
    // The browser's own count of device pixels, which rounding cannot guess. Where it is no such count
    // (an emulated scale gives CSS pixels), the guess.
    const pixels = (css: number, count = 0): number => Math.max(1, Math.abs(count - css * scale) < 2 ? count : Math.round(css * scale));
    return { width: pixels(box.width, exact?.inlineSize), height: pixels(box.height, exact?.blockSize), scale };
  }

  private listen(signal: AbortSignal): void {
    const { canvas } = this;
    const input = (input: Input): void => this.tell({ kind: 'input', input });
    /** Where an event is, in the picture's pixels. */
    const at = (e: MouseEvent): { x: number; y: number } => {
      const { left, top, width, height } = canvas.getBoundingClientRect();
      return { x: ((e.clientX - left) / width) * this.setting.width, y: ((e.clientY - top) / height) * this.setting.height };
    };
    const point = (e: PointerEvent, deed: Deed): void => {
      const tool = e.pointerType === 'mouse' ? 'mouse' : e.pointerType === 'pen' ? 'pen' : 'finger';
      this.here.set(e.pointerId, tool);
      input({ tag: 'pointer', val: { id: e.pointerId, tool, deed, ...at(e) } });
      if (deed.tag === 'gone' || (deed.tag === 'up' && tool === 'finger')) this.here.delete(e.pointerId);
    };
    /** A press, or a mouse's further button, which the browser tells as a move. */
    const press = (e: PointerEvent): void => {
      const button = BUTTONS[e.button];
      if (!button) return e.type === 'pointermove' ? point(e, { tag: 'move' }) : undefined;
      const down = (e.buttons & [1, 4, 2][e.button]!) !== 0;
      point(e, { tag: down ? 'down' : 'up', val: button });
    };
    const on = <K extends keyof HTMLElementEventMap>(type: K, hear: (e: HTMLElementEventMap[K]) => void): void =>
      canvas.addEventListener(type, hear, { signal, passive: false });
    on('pointerdown', (e) => {
      // Followed when it leaves the canvas.
      canvas.setPointerCapture(e.pointerId);
      canvas.focus({ preventScroll: true });
      press(e);
    });
    on('pointermove', press);
    on('pointerup', press);
    const gone = (e: PointerEvent): void => {
      if (this.here.has(e.pointerId)) point(e, { tag: 'gone' });
    };
    on('pointercancel', gone);
    on('pointerleave', gone);
    on('contextmenu', (e) => e.preventDefault());
    on('wheel', (e) => {
      if (!this.uses.scroll) return;
      e.preventDefault();
      const { width, height, scale } = this.setting;
      // Pixels, lines or pages, as the browser counts.
      const [right, down] = [[scale, scale], [16 * scale, 16 * scale], [width, height]][e.deltaMode]!;
      input({ tag: 'scroll', val: { ...at(e), right: e.deltaX * right!, down: e.deltaY * down! } });
    });

    const held = new Set<string>();
    const mine = (e: KeyboardEvent): boolean => {
      const { keys } = this.uses;
      if (e.isComposing || e.code === '') return false;
      if (keys.tag === 'these') return keys.val.includes(e.code) && !e.ctrlKey && !e.altKey && !e.metaKey;
      return keys.tag === 'all';
    };
    on('keydown', (e) => {
      if (e.code === 'Escape') {
        e.preventDefault();
        if (e.repeat) return;
        clearTimeout(this.hold);
        this.hold = setTimeout(() => this.around.out(), HELD);
        void this.back();
        return;
      }
      if (!mine(e)) return;
      e.preventDefault();
      held.add(e.code);
      // Names of keys that type nothing are longer than what a key types.
      const text = [...e.key].length === 1 ? e.key : undefined;
      input({ tag: 'key', val: { press: e.repeat ? 'again' : 'down', place: e.code, text } });
    });
    on('keyup', (e) => {
      if (e.code === 'Escape') clearTimeout(this.hold);
      else if (held.delete(e.code)) input({ tag: 'key', val: { press: 'up', place: e.code } });
    });
    on('blur', () => {
      clearTimeout(this.hold);
      // Said by the setting alone: every key is let go.
      held.clear();
    });
  }
}
