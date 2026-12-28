// What the person writes, for a view that draws its text itself (`bramble:text`, decision 0112). The keyboard
// belongs to the browser, and it writes only into a field of the page: one is laid unseen over the view's
// caret, holds the same text, and each change to it is told as an edit. Fetched when a view first asks.

import type { Edit, Field, Range, Written } from './view-words.js';

type Box = HTMLInputElement | HTMLTextAreaElement;

/** What the host of the view does for it. */
export interface Keyboard {
  hear(field: number, word: Written): void;
  /** The box is there: its keys are to be listened to. */
  opened(box: Box): void;
  /** Something for the person, or no more. */
  say(line: string): void;
  /** The person writes in it, or no more. */
  focused(on: boolean): void;
}

/** How the unseen box lies over the view. */
const UNSEEN: Partial<CSSStyleDeclaration> = {
  position: 'absolute', width: '2px', margin: '0', padding: '0', border: '0', outline: 'none', opacity: '0', pointerEvents: 'none',
  resize: 'none', overflow: 'hidden', whiteSpace: 'pre', font: '400 16px/1 monospace',
};
const BUBBLE: Partial<CSSStyleDeclaration> = {
  position: 'fixed', zIndex: '9', display: 'flex', borderRadius: '22px', overflow: 'hidden', background: '#33363a',
  boxShadow: '0 2px 10px #0008', touchAction: 'manipulation',
};
const OFFER: Partial<CSSStyleDeclaration> = {
  height: '44px', margin: '0', padding: '0 14px', border: '0', borderRadius: '0', background: 'none', color: '#fff',
  font: '500 14px system-ui, sans-serif', whiteSpace: 'nowrap',
};
/** How far from the text the bubble lies, and from the window's edges at the least. */
const AWAY = 8;

/** Whether the browser will take a clipboard's use for the person's own. */
const acted = (): boolean => navigator.userActivation?.isActive ?? true;

/** Never in the middle of a character. */
const whole = (text: string, at: number, by: 1 | -1): number => {
  const high = text.charCodeAt(at - 1);
  const low = text.charCodeAt(at);
  return high >= 0xd800 && high < 0xdc00 && low >= 0xdc00 && low < 0xe000 ? at + by : at;
};

/** What was done to `old` to make it `now`: the least that says it. */
export function between(old: string, now: string): { replaced: Range; text: string } {
  const most = Math.min(old.length, now.length);
  let start = 0;
  while (start < most && old.charCodeAt(start) === now.charCodeAt(start)) start += 1;
  start = Math.min(whole(old, start, -1), whole(now, start, -1));
  let same = 0;
  while (same < most - start && old.charCodeAt(old.length - 1 - same) === now.charCodeAt(now.length - 1 - same)) same += 1;
  same = Math.min(old.length - whole(old, old.length - same, 1), now.length - whole(now, now.length - same, 1));
  return { replaced: { start, end: old.length - same }, text: now.slice(start, now.length - same) };
}

/** The text and what is chosen of it after an edit; where a place lies past the end, the end is meant. */
export function after(text: string, edit: Edit): { text: string; selected: Range } {
  const end = Math.min(edit.replaced.end, text.length);
  const start = Math.min(edit.replaced.start, end);
  const made = text.slice(0, start) + edit.text + text.slice(end);
  const within = (at: number): number => Math.min(at, made.length);
  return { text: made, selected: { start: within(edit.selected.start), end: within(edit.selected.end) } };
}

export class Typing {
  private box: Box | undefined;
  private field: Field | undefined;
  /** What the view was told last, and what of it the view has not said to have. */
  private text = '';
  private selected: Range = { start: 0, end: 0 };
  private count = 0;
  private open: Edit[] = [];
  /** What can be done with the text, while it is offered. */
  private bubble: HTMLElement | undefined;
  /** Something was written since the view last made the text another: the browser can undo it. */
  undoes = false;
  /** That a paste could not be was said. */
  private failed = false;
  /** Where the keyboard's composing began, and what it has composed. */
  private composed: { start: number; text: string } | undefined;

  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly keyboard: Keyboard,
    /** What is chosen can be taken out of the text, and not only copied. */
    private readonly cuts: boolean,
  ) {
    document.addEventListener('selectionchange', this.chosen);
  }

  write(field: Field): void {
    const old = this.field;
    if (old?.id !== field.id) {
      this.count = field.taken;
      this.open = [];
    }
    // A change of what kind of field it is, is another box for the browser.
    const other = !old || old.id !== field.id || old.lines !== field.lines || old.secret !== field.secret;
    this.field = field;
    this.open = this.open.filter((edit) => edit.count > field.taken);
    let now = { text: field.text, selected: field.selected };
    for (const edit of this.open) now = after(now.text, edit);
    const last = this.box;
    const box = other ? this.make(field) : last!;
    this.dress(box, field);
    this.text = now.text;
    if (box.value !== now.text) {
      this.composed = undefined;
      this.undoes = false;
      box.value = now.text;
    }
    this.selected = now.selected;
    if (box.selectionStart !== now.selected.start || box.selectionEnd !== now.selected.end) box.setSelectionRange(now.selected.start, now.selected.end);
    if (other) {
      this.box = box;
      this.canvas.after(box);
      this.keyboard.opened(box);
      box.focus({ preventScroll: true });
      last?.remove();
    }
    // What is chosen may be another.
    if (this.bubble) this.show();
    // What such a box cannot hold, a line's end in one line, is put right in the view's text too.
    this.told();
  }

  /** The view has no field now, or the person has left it. */
  leave(): void {
    const { box } = this;
    if (!box) return;
    const here = document.activeElement === box;
    this.box = this.field = undefined;
    this.composed = undefined;
    this.open = [];
    this.withdraw();
    if (here) this.canvas.focus({ preventScroll: true });
    box.remove();
  }

  copy(text: string): void {
    if (acted()) void navigator.clipboard.writeText(text).catch((err) => console.warn('copy:', err));
  }

  async paste(): Promise<void> {
    const { box } = this;
    if (!box) return;
    try {
      if (!acted()) throw new Error('nothing was pressed for it');
      const text = await navigator.clipboard.readText();
      if (box !== this.box) return;
      box.setRangeText(text, box.selectionStart ?? 0, box.selectionEnd ?? 0, 'end');
      this.told();
    } catch (err) {
      console.warn('paste:', err);
      this.failed = true;
      this.keyboard.say('The browser did not let this page read what you copied. Paste with the browser\u2019s own menu, or allow it for this page.');
    }
  }

  /** The person pressed long here, in the picture's pixels: on the text, what can be done with it is offered beside its caret. */
  offer({ x, y }: { x: number; y: number }): void {
    const place = this.field?.place;
    if (place && x >= place.x && x < place.x + place.width && y >= place.y && y < place.y + place.height) this.show();
  }

  /** It is offered no more. */
  withdraw(): void {
    this.bubble?.remove();
    this.bubble = undefined;
  }

  private show(): void {
    const { box, field, canvas } = this;
    this.withdraw();
    if (!box || !field) return;
    const [start, end] = [box.selectionStart ?? 0, box.selectionEnd ?? 0];
    const chosen = field.secret ? '' : box.value.slice(start, end);
    const bubble = document.createElement('div');
    bubble.setAttribute('role', 'toolbar');
    bubble.setAttribute('aria-label', field.label);
    Object.assign(bubble.style, BUBBLE);
    const offer = (what: string, does: () => void, stays = false): void => {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = what;
      Object.assign(button.style, OFFER);
      button.addEventListener('click', () => {
        if (!stays) this.withdraw();
        does();
      });
      bubble.append(button);
    };
    if (chosen && this.cuts) {
      offer('Cut', () => {
        this.copy(chosen);
        box.setRangeText('', start, end, 'end');
        this.told();
      });
    }
    if (chosen) offer('Copy', () => this.copy(chosen));
    offer('Paste', () => void this.paste());
    if (box.value.trim() !== '' && end - start < box.value.length) {
      offer('Select all', () => {
        box.select();
        this.told();
        this.show();
      }, true);
    }
    // The person goes on writing in the box.
    bubble.addEventListener('pointerdown', (e) => e.preventDefault());
    bubble.addEventListener('mousedown', (e) => e.preventDefault());
    canvas.after(bubble);
    const lies = canvas.getBoundingClientRect();
    const [across, down] = [lies.width / canvas.width, lies.height / canvas.height];
    const { x, y, width, height } = field.caret;
    const [top, bottom] = [lies.top + y * down, lies.top + (y + height) * down];
    const { offsetWidth: wide, offsetHeight: tall } = bubble;
    const left = lies.left + (x + width / 2) * across - wide / 2;
    const over = top - AWAY - tall;
    bubble.style.left = `${Math.max(AWAY, Math.min(left, document.documentElement.clientWidth - wide - AWAY))}px`;
    bubble.style.top = `${over > AWAY ? over : bottom + AWAY}px`;
    this.bubble = bubble;
  }

  /** Whether the person writes in it. */
  has(at: Element | null): boolean {
    return at !== null && at === this.box;
  }

  /** Enter in one line. */
  entered(): void {
    if (this.field) this.keyboard.hear(this.field.id, { tag: 'entered' });
  }

  /** The person put the keyboard away, or went elsewhere. */
  left(): void {
    const { field } = this;
    if (!field) return;
    this.leave();
    this.keyboard.hear(field.id, { tag: 'left' });
  }

  end(): void {
    document.removeEventListener('selectionchange', this.chosen);
    this.withdraw();
    this.box?.remove();
    this.box = this.field = undefined;
  }

  private make(field: Field): Box {
    const box = document.createElement(field.lines && !field.secret ? 'textarea' : 'input');
    if (field.secret) (box as HTMLInputElement).type = 'password';
    box.className = 'viewtext';
    Object.assign(box.style, UNSEEN);
    box.autocomplete = 'off';
    box.addEventListener('compositionstart', () => (this.composed = { start: box.selectionStart ?? 0, text: '' }));
    box.addEventListener('compositionupdate', (e) => this.composed && (this.composed.text = (e as CompositionEvent).data));
    box.addEventListener('compositionend', () => {
      this.composed = undefined;
      this.told(true);
    });
    box.addEventListener('input', () => {
      this.undoes = true;
      this.withdraw();
      this.told();
    });
    box.addEventListener('focus', () => this.keyboard.focused(true));
    box.addEventListener('blur', () => {
      if (box !== this.box) return;
      this.keyboard.focused(false);
      // The window alone went: the field is still the one to write in.
      if (document.activeElement !== box) this.left();
    });
    return box;
  }

  private dress(box: Box, field: Field): void {
    box.setAttribute('aria-label', field.label);
    box.inputMode = field.mode;
    box.enterKeyHint = field.enter;
    const corrected = field.corrected && !field.secret;
    box.spellcheck = corrected;
    box.setAttribute('autocorrect', corrected ? 'on' : 'off');
    box.autocapitalize = corrected ? 'sentences' : 'none';
    // At the caret: there the browser puts its list of guesses.
    const { width, height } = this.canvas;
    const [x, y] = [100 / width, 100 / height];
    Object.assign(box.style, { left: `${field.caret.x * x}%`, top: `${field.caret.y * y}%`, height: `${field.caret.height * y}%` });
  }

  private readonly chosen = (): void => this.told();

  /** Tells the view what is another in the box since it was told last; `ended`: of the composing too. */
  private told(ended = false): void {
    const { box, field } = this;
    if (!box || !field) return;
    const text = box.value;
    const selected = { start: box.selectionStart ?? text.length, end: box.selectionEnd ?? text.length };
    const moved = selected.start !== this.selected.start || selected.end !== this.selected.end;
    if (text === this.text && !moved && !ended) return;
    const edit: Edit = {
      count: (this.count += 1),
      ...(text === this.text ? { replaced: { start: selected.start, end: selected.start }, text: '' } : between(this.text, text)),
      selected,
      composing: this.composing(text, selected.end),
    };
    this.text = text;
    this.selected = selected;
    if (this.failed) {
      this.failed = false;
      this.keyboard.say('');
    }
    this.open.push(edit);
    this.keyboard.hear(field.id, { tag: 'edit', val: edit });
  }

  private composing(text: string, caret: number): Range | undefined {
    const { composed } = this;
    if (!composed?.text) return undefined;
    const at = (start: number): boolean => start >= 0 && text.startsWith(composed.text, start);
    // A keyboard may take up a word that stood there already, and its caret is then at the end of it.
    const start = at(composed.start) ? composed.start : caret - composed.text.length;
    if (!at(start)) return undefined;
    composed.start = start;
    return { start, end: start + composed.text.length };
  }
}
