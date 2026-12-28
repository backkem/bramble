// The page's side of one view, whichever it is: the host of `bramble:screen` (decision 0098) for one
// <canvas>. It tells the view its screen and the input that is its own, and keeps the way out: the view
// is asked whether it goes a step back, never whether it may be left.

import type { Audio } from './view-audio.js';
import type { Typing } from './view-text.js';
import type { Answer, Deed, Edges, FromProgram, FromSenses, FromView, Input, Setting, Source, ToView, Trial, Uses } from './view-words.js';

/** What the page around a view does for it. */
export interface Around {
  /** The words that belong beside the picture. */
  say(line: string): void;
  /** The view has started, or is at its end, with a sentence for the person. */
  state(is: 'on' | 'failed' | 'closed', sentence?: string): void;
  /** Whether its microphone is open: to be seen for as long as it is, where the view cannot draw. */
  hears(on: boolean): void;
  /** The person leaves the view: out of the whole screen, or on to the rest of the page. */
  out(): void;
  /**
   * What a terminal's program is about, beside its screen. With it the view is a terminal: what is chosen there was not
   * written there, and Cut is not offered.
   */
  program?(word: FromProgram): void;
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

/** How long a finger stays on a text until what can be done with it is offered, in milliseconds, and how far it may move. */
const PRESSED = 450;
const STAYS = 8;

/** What a keyboard takes of the page's height at the least, in its pixels: less is a browser's own bar. */
const KEYBOARD = 100;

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

/** Where Alt writes further letters. */
const MAC = /Mac|iP/.test(navigator.platform);

/**
 * Whether a key does something to the text of the box it goes to, and is no key of the view's then. In an empty text most
 * keys do nothing: so a view that wants the keys and what a keyboard composes has a field that it keeps empty.
 */
function writes(e: KeyboardEvent, box: HTMLInputElement | HTMLTextAreaElement, undoes: boolean): boolean {
  const { key } = e;
  const full = box.value !== '';
  const chosen = box.selectionStart !== box.selectionEnd;
  if (/^(F\d+|Shift|Control|Alt|AltGraph|Meta|Tab|\w+Lock)$/.test(key)) return false;
  // The older keys for Paste and Copy.
  if (key === 'Insert') return e.shiftKey || (e.ctrlKey && chosen);
  if (/^(Page|Arrow)(Up|Down)$/.test(key)) return full && box instanceof HTMLTextAreaElement;
  if (/^(Arrow\w+|Home|End|Backspace|Delete)$/.test(key)) return full;
  const command = e.ctrlKey || e.metaKey;
  // Control and Alt together are AltGr.
  if (e.altKey) return command || MAC || e.getModifierState('AltGraph');
  if (!command || key === 'Enter') return true;
  if (/^[cx]$/i.test(key)) return chosen;
  if (/^[yz]$/i.test(key)) return undoes;
  return /^v$/i.test(key) || (full && /^a$/i.test(key));
}

interface Waiting {
  answer: (word: Answer) => void;
  fail: (error: Error) => void;
}

export class ViewHost {
  private readonly worker = new Worker(new URL('view.js', import.meta.url), { type: 'module' });
  private readonly waiting: Waiting[] = [];
  private uses: Uses = { keys: { tag: 'none' }, scroll: false };
  private readonly watched = new AbortController();
  private readonly observers: { disconnect(): void }[] = [];
  /** The pointers that are down, or a mouse that is over the view. */
  private readonly here = new Map<number, 'finger' | 'pen' | 'mouse'>();
  /** The keys that are down. */
  private readonly held = new Set<string>();
  private inSight = true;
  /** The view's own code runs: from here on silence is the view's, not the network's. */
  private begun = false;
  private hold: ReturnType<typeof setTimeout> | undefined;
  /** What the page itself has laid over the view, beside a keyboard. */
  private covers: Edges = { left: 0, top: 0, right: 0, bottom: 0 };
  /** What it writes, plays and hears by: fetched when it first asks (decision 0112). */
  private typing: Typing | undefined;
  private text: Promise<Typing> | undefined;
  private audio: Promise<Audio> | undefined;
  setting: Setting;
  /** For the checks: how the start went. */
  times: Record<string, number> | undefined;
  failed: Error | undefined;

  /**
   * `keeps` names the place where this view keeps a little from one opening to the next (decision 0107): the
   * same for each version of it, and another for every other view. Without it the view has no store.
   */
  constructor(
    readonly canvas: HTMLCanvasElement,
    component: Source,
    private readonly around: Around,
    trial: Trial = {},
    keeps?: string,
    program?: string,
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
    this.tell({ kind: 'start', component, canvas: surface, setting: this.setting, trial, keeps, program }, [surface]);

    const { signal } = this.watched;
    dark.addEventListener('change', () => this.change({ dark: dark.matches }), { signal });
    calm.addEventListener('change', () => this.change({ calm: calm.matches }), { signal });
    document.addEventListener('visibilitychange', () => this.change({ shown: seen() }), { signal });
    canvas.addEventListener('focus', () => this.change({ focused: true }), { signal });
    canvas.addEventListener('blur', (e) => this.typing?.has(e.relatedTarget as Element | null) || this.change({ focused: false }), { signal });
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
    this.covers = css;
    this.covered();
  }

  private covered(): void {
    const { scale } = this.setting;
    const pixels = (n: number): number => Math.round(n * scale);
    const { left, top, right, bottom } = this.covers;
    this.change({ covered: { left: pixels(left), top: pixels(top), right: pixels(right), bottom: pixels(Math.max(bottom, this.keyboard())) } });
  }

  /** How much of the view an on-screen keyboard lies over, in the page's pixels. */
  private keyboard(): number {
    const seen = window.visualViewport;
    if (!this.typing?.has(document.activeElement) || !seen) return 0;
    if (document.documentElement.clientHeight - seen.height * seen.scale < KEYBOARD) return 0;
    return Math.max(0, this.canvas.getBoundingClientRect().bottom - seen.offsetTop - seen.height);
  }

  /**
   * There is a real keyboard, known before its first key: a view that takes text then has a field for what the browser
   * puts in by itself, a paste from its menu. Told as a key that does nothing.
   */
  keyed(): void {
    for (const press of ['down', 'up'] as const) this.tell({ kind: 'input', input: { tag: 'key', val: { press, place: 'ShiftLeft' } } });
  }

  /** The person ends what a view hears. */
  deaf(): void {
    void this.audio?.then((audio) => audio.deaf());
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
    else if (word.kind === 'joins' || word.kind === 'joined' || word.kind === 'told' || word.kind === 'follow') this.around.program?.(word);
    else if (word.kind === 'back' || word.kind === 'close' || word.kind === 'tick' || word.kind === 'look' || word.kind === 'read') this.waiting.shift()?.answer(word);
    else void this.serve(word).catch((err) => console.error(err));
  }

  /** Text, sound and the microphone. Each of the two waits for its part of the page, so all that is asked of it keeps its order. */
  private async serve(word: FromSenses): Promise<void> {
    switch (word.kind) {
      case 'write':
        return (await this.writes()).write(word.field);
      case 'leave':
        return (await this.writes()).leave();
      case 'copy':
        return (await this.writes()).copy(word.text);
      case 'paste':
        return (await this.writes()).paste();
      case 'play':
        return (await this.sounds()).play(word.id, word.rate, word.channels);
      case 'stop':
        return (await this.sounds()).stop(word.id);
      case 'listen':
        return (await this.sounds()).listen(word.id, word.rate, word.voice);
      case 'deaf':
        return (await this.sounds()).deaf(word.id);
    }
  }

  private writes(): Promise<Typing> {
    return (this.text ??= import('./view-text.js').then(({ Typing }) => {
      const { signal } = this.watched;
      const typing = new Typing(this.canvas, {
        hear: (field, word) => this.tell({ kind: 'written', field, word }),
        opened: (box) => this.keys(box, signal),
        say: (line) => this.around.say(line),
        focused: (on) => {
          this.change({ focused: on });
          this.covered();
        },
      }, !this.around.program);
      // The person puts an on-screen keyboard away without a word but this.
      let up = false;
      for (const change of ['resize', 'scroll']) {
        window.visualViewport?.addEventListener(change, () => {
          this.covered();
          const now = this.keyboard() > 0;
          if (up && !now) typing.left();
          up = now;
        }, { signal });
      }
      signal.addEventListener('abort', () => typing.end());
      return (this.typing = typing);
    }));
  }

  private sounds(): Promise<Audio> {
    return (this.audio ??= import('./view-audio.js').then(({ Audio }) => {
      const audio = new Audio(
        {
          opened: (id, port) => this.tell({ kind: 'opened', id, port }, port ? [port] : []),
          refused: (id, trouble) => this.tell({ kind: 'refused', id, trouble }),
          closed: (id) => this.tell({ kind: 'closed', id }),
          hears: (on) => this.around.hears(on),
        },
        this.setting.shown,
      );
      const { signal } = this.watched;
      if (signal.aborted) audio.end();
      signal.addEventListener('abort', () => audio.end());
      return audio;
    }));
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
    const { shown } = this.setting;
    this.setting = next;
    if (next.shown !== shown) void this.audio?.then((audio) => audio.show(this.setting.shown));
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
    const button = (e: PointerEvent): void => {
      const which = BUTTONS[e.button];
      if (!which) return e.type === 'pointermove' ? point(e, { tag: 'move' }) : undefined;
      const down = (e.buttons & [1, 4, 2][e.button]!) !== 0;
      point(e, { tag: down ? 'down' : 'up', val: which });
    };
    const on = <K extends keyof HTMLElementEventMap>(type: K, hear: (e: HTMLElementEventMap[K]) => void): void =>
      canvas.addEventListener(type, hear, { signal, passive: false });
    /** A finger that came down alone and stays where it did, on the text: as under any other, what can be done with it comes. */
    let press: { timer: ReturnType<typeof setTimeout>; x: number; y: number } | undefined;
    const lift = (): void => {
      clearTimeout(press?.timer);
      press = undefined;
    };
    on('pointerdown', (e) => {
      this.typing?.withdraw();
      lift();
      if (e.pointerType !== 'mouse' && this.here.size === 0) {
        press = { timer: setTimeout(() => this.typing?.offer(at(e)), PRESSED), x: e.clientX, y: e.clientY };
      }
      // Followed when it leaves the canvas.
      canvas.setPointerCapture(e.pointerId);
      // Who writes goes on writing: whether a touch ends that, the view says.
      if (!this.typing?.has(document.activeElement)) canvas.focus({ preventScroll: true });
      button(e);
    });
    on('mousedown', (e) => {
      if (this.typing?.has(document.activeElement)) e.preventDefault();
    });
    on('pointermove', (e) => {
      if (press && Math.hypot(e.clientX - press.x, e.clientY - press.y) > STAYS) lift();
      button(e);
    });
    on('pointerup', (e) => {
      lift();
      button(e);
    });
    const gone = (e: PointerEvent): void => {
      lift();
      if (this.here.has(e.pointerId)) point(e, { tag: 'gone' });
    };
    on('pointercancel', gone);
    on('pointerleave', gone);
    on('contextmenu', (e) => {
      e.preventDefault();
      // A mouse's: a finger's long press is seen to above, on every system the same.
      if (!press && (e as PointerEvent).pointerType !== 'touch') this.typing?.offer(at(e));
    });
    on('wheel', (e) => {
      if (!this.uses.scroll) return;
      e.preventDefault();
      const { width, height, scale } = this.setting;
      // Pixels, lines or pages, as the browser counts.
      const [right, down] = [[scale, scale], [16 * scale, 16 * scale], [width, height]][e.deltaMode]!;
      input({ tag: 'scroll', val: { ...at(e), right: e.deltaX * right!, down: e.deltaY * down! } });
    });

    this.keys(canvas, signal);
  }

  /** Has the view hear the keys that are its own, from its canvas or from the box that the person writes in. */
  private keys(at: HTMLElement, signal: AbortSignal): void {
    const { held } = this;
    const input = (input: Input): void => this.tell({ kind: 'input', input });
    const on = <K extends keyof HTMLElementEventMap>(type: K, hear: (e: HTMLElementEventMap[K]) => void): void => at.addEventListener(type, hear, { signal });
    const mine = (e: KeyboardEvent): boolean => {
      const { keys } = this.uses;
      if (e.code === '') return false;
      if (keys.tag === 'these') return keys.val.includes(e.code) && !e.ctrlKey && !e.altKey && !e.metaKey;
      return keys.tag === 'all';
    };
    on('keydown', (e) => {
      if (e.isComposing) return;
      if (e.code === 'Escape') {
        e.preventDefault();
        if (e.repeat) return;
        clearTimeout(this.hold);
        this.hold = setTimeout(() => this.around.out(), HELD);
        // The way back out of a text is out of the text.
        if (at === this.canvas) void this.back();
        else this.typing?.left();
        return;
      }
      if (at !== this.canvas) {
        const lines = at instanceof HTMLTextAreaElement;
        if (e.key === 'Enter' && !lines) {
          e.preventDefault();
          if (!e.repeat) this.typing?.entered();
          return;
        }
        if (writes(e, at as HTMLInputElement | HTMLTextAreaElement, this.typing?.undoes ?? false)) return;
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
    on('blur', (e) => {
      const to = e.relatedTarget as Element | null;
      if (to && (to === this.canvas || this.typing?.has(to))) return;
      clearTimeout(this.hold);
      // Said by the setting alone: every key is let go.
      held.clear();
    });
  }
}
